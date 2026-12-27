require "yaml"

workflow_path = ".github/workflows/update.yml"
workflow_text = File.read(workflow_path, encoding: "UTF-8")
workflow = YAML.load_file(workflow_path)
collect = workflow.dig("jobs", "collect")
collect_permissions = collect.fetch("permissions")
steps = collect.fetch("steps")
initial_status = steps.find { |step| step["name"] == "Start Update Configs status" }
latest_status = steps.find { |step| step["name"] == "Attach Update Configs status to latest commit" }
final_job = workflow.dig("jobs", "update-status")
cleanup_steps = workflow.dig("jobs", "cleanup", "steps")
cleanup_checkout = cleanup_steps.select { |step| step["uses"].to_s.start_with?("actions/checkout@") }

abort "Update Configs collect job must retain its compact 16-step tree" unless steps.length == 16
abort "Update Configs cleanup must retain exactly one direct checkout" unless cleanup_checkout.length == 1
abort "Cleanup checkout must configure Git initial branch as main" unless
  cleanup_checkout.first.dig("env", "GIT_CONFIG_COUNT") == "1" &&
    cleanup_checkout.first.dig("env", "GIT_CONFIG_KEY_0") == "init.defaultBranch" &&
    cleanup_checkout.first.dig("env", "GIT_CONFIG_VALUE_0") == "main"

abort "Update Configs must publish commit statuses instead of Check Runs" unless
  collect_permissions["statuses"] == "write" && !workflow_text.include?("checks: write") &&
    workflow_text.include?("github.rest.repos.createCommitStatus") &&
    !workflow_text.include?("github.rest.checks.create") && !workflow_text.include?("github.rest.checks.update")

abort "The initial Update Configs status must be attached to the workflow commit" unless
  initial_status && initial_status.dig("with", "script").include?("sha: context.sha") &&
    initial_status.dig("with", "script").include?('state: "pending"') &&
    initial_status.dig("with", "script").include?('context: "Update Configs"') &&
    initial_status.dig("with", "script").include?("target_url: runUrl")

checkout_step = steps.find { |step| step["name"] == "Checkout source" }
checkout_index = steps.index(checkout_step)
checkout_status = steps.find { |step| step["name"] == "Update status after checkout" }
abort "Update Configs must use the official checkout action before loading local actions" unless
  checkout_step && checkout_step["uses"] == "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1" &&
    checkout_step["id"] == "checkout" && checkout_index == 1 &&
    checkout_step.dig("with", "fetch-depth") == 16 && checkout_step.dig("with", "show-progress") == false &&
    checkout_step.dig("env", "GIT_CONFIG_COUNT") == "1" &&
    checkout_step.dig("env", "GIT_CONFIG_KEY_0") == "init.defaultBranch" &&
    checkout_step.dig("env", "GIT_CONFIG_VALUE_0") == "main"
abort "Update Configs must report checkout progress with the pinned GitHub script action" unless
  checkout_status && steps.index(checkout_status) > checkout_index &&
    checkout_status["if"].include?("steps.checkout.outcome != 'skipped'") &&
    checkout_status["continue-on-error"] == true &&
    checkout_status["uses"] == "actions/github-script@3a2844b7e9c422d3c10d287c895573f7108da1b3" &&
    checkout_status.dig("env", "STATUS_SHA") == "${{ steps.update-check.outputs.status_sha }}" &&
    checkout_status.dig("env", "STEP_OUTCOME") == "${{ steps.checkout.outcome }}" &&
    checkout_status.dig("env", "CURRENT_STAGE") == "Checkout source" &&
    checkout_status.dig("env", "NEXT_STAGE") == "Preparing update environment" &&
    checkout_status.dig("with", "script").include?("Failed: ${process.env.CURRENT_STAGE}") &&
    checkout_status.dig("with", "script").include?('context: "Update Configs"')
abort "No local composite action may be loaded before the repository checkout" unless
  steps.each_with_index.all? { |step, index| !step["uses"].to_s.start_with?("./") || index > checkout_index }
prepare_step = steps.find { |step| step["name"] == "Prepare update environment" }
abort "Update Configs must group preparation and its progress status into one step" unless
  prepare_step && prepare_step["uses"] == "./.github/actions/prepare-update" &&
    prepare_step.dig("with", "status_sha") == "${{ steps.update-check.outputs.status_sha }}" &&
    prepare_step.dig("with", "current_stage") == "Prepare update environment" &&
    prepare_step.dig("with", "next_stage") == "Discovering GitHub subscription sources" &&
    !steps.any? { |step| step["name"] == "Update status after preparation" }

prepare_action = YAML.load_file(".github/actions/prepare-update/action.yml")
prepare_steps = prepare_action.dig("runs", "steps")
prepare_status = prepare_steps.find { |step| step["name"] == "Update Update Configs status" }
abort "Preparation must preserve its original required operations in a compact stage list" unless
  prepare_steps.length == 11 &&
    %w[rust-toolchain validation-cores keys caches rust-version install-build save-caches ruby-setup ruby-verify python-setup].all? { |id| prepare_steps.any? { |step| step["id"] == id } } &&
    %w[status_sha current_stage next_stage].all? { |name| prepare_action.dig("inputs", name, "required") == true }
abort "Preparation must keep cache restoration and cache persistence in their original order" unless
  prepare_steps.index(prepare_steps.find { |step| step["name"] == "Restore reusable caches" }) <
    prepare_steps.index(prepare_steps.find { |step| step["name"] == "Set up Rust and record version" }) &&
    prepare_steps.index(prepare_steps.find { |step| step["name"] == "Set up Rust and record version" }) <
    prepare_steps.index(prepare_steps.find { |step| step["name"] == "Install validation cores and build Rust" }) &&
    prepare_steps.index(prepare_steps.find { |step| step["name"] == "Install validation cores and build Rust" }) <
    prepare_steps.index(prepare_steps.find { |step| step["name"] == "Save reusable caches" })
abort "Preparation must preserve always-on progress status reporting" unless
  prepare_status && prepare_status["if"] == "always() && inputs.status_sha != ''" &&
    prepare_status["continue-on-error"] == true && prepare_status["uses"] == "actions/github-script@3a2844b7e9c422d3c10d287c895573f7108da1b3" &&
    prepare_status.dig("env", "STATUS_SHA") == "${{ inputs.status_sha }}" &&
    prepare_status.dig("env", "CURRENT_STAGE") == "${{ inputs.current_stage }}" &&
    prepare_status.dig("env", "NEXT_STAGE") == "${{ inputs.next_stage }}" &&
    prepare_status.dig("with", "script").include?('const failed = stages.some(stage => stage.outcome !== "success");') &&
    prepare_status.dig("with", "script").include?("Failed: ${process.env.CURRENT_STAGE}")

stage_steps = steps.select { |step| step["uses"] == "./.github/actions/run-update-stage" }
expected_stage_ids = %w[discovery collect_transport build_light generate_base64 prepare_outputs publish persist_light_state]
abort "Each update stage must have one compact header and one progress update" unless
  stage_steps.length == 7 && stage_steps.map { |step| step["id"] } == expected_stage_ids &&
    stage_steps.all? { |step| step.dig("with", "status_sha") == "${{ steps.update-check.outputs.status_sha }}" }
abort "Source discovery must receive its token through a composite-action input" unless
  stage_steps[0].dig("with", "github_token") == "${{ github.token }}"
abort "Observation-aware stages must receive their secret and health mode through composite-action inputs" unless
  stage_steps[1].dig("with", "observation_hmac_key") == "${{ secrets.PROXYRIFT_OBSERVATION_HMAC_KEY }}" &&
    stage_steps[1].dig("with", "observation_target_health") == "enabled" &&
    stage_steps[2].dig("with", "observation_hmac_key") == "${{ secrets.PROXYRIFT_OBSERVATION_HMAC_KEY }}"
abort "Light-state recovery must receive its GitHub token through a composite-action input" unless
  stage_steps.last.dig("with", "gh_token") == "${{ github.token }}"
abort "Light-state recovery must preserve its original success/failure condition" unless
  stage_steps.last["if"] == "always() && steps.build_light.outcome == 'success' && steps.prepare_outputs.outcome == 'failure'"

stage_action = YAML.load_file(".github/actions/run-update-stage/action.yml")
stage_action_steps = stage_action.dig("runs", "steps")
stage_run = stage_action_steps.find { |step| step["id"] == "stage" }
status_step = stage_action_steps.find { |step| step["name"] == "Update Update Configs status" }
abort "Grouped update stages must preserve their command, explicit environment, and status reporting" unless
  stage_action_steps.length == 2 && stage_run && stage_run["run"] == "${{ inputs.command }}" &&
    stage_run.dig("env", "GITHUB_TOKEN") == "${{ inputs.github_token }}" &&
    stage_run.dig("env", "GH_TOKEN") == "${{ inputs.gh_token }}" &&
    stage_run.dig("env", "PROXYRIFT_OBSERVATION_HMAC_KEY") == "${{ inputs.observation_hmac_key }}" &&
    stage_run.dig("env", "PROXYRIFT_OBSERVATION_TARGET_HEALTH") == "${{ inputs.observation_target_health }}" &&
    stage_run.dig("env", "PROXYRIFT_TMP_DIR") == "${{ inputs.tmp_dir }}" &&
    status_step && status_step["if"].include?("always()") && status_step["if"].include?("steps.stage.outcome != 'skipped'") &&
    status_step["continue-on-error"] == true && status_step.dig("with", "script").include?("github.rest.repos.createCommitStatus") &&
    status_step.dig("with", "script").include?('context: "Update Configs"')

abort "Grouped update stages must retain an unambiguous logical stage order" unless
  stage_steps.map { |step| step.dig("with", "stage_name") } == [
    "Discover GitHub subscription sources",
    "Collect and transport-test configs",
    "Build Light subscription",
    "Generate subscriptions",
    "Prepare published outputs",
    "Publish generated changes",
    "Persist Light learning state"
  ]

ml_evaluator = steps.find { |step| step["id"] == "ml_intelligence_v2" }
latest_main = steps.find { |step| step["id"] == "latest-main" }
abort "The run summary must expose the optional ML V2 evaluator outcome" unless
  ml_evaluator && ml_evaluator["continue-on-error"] == true && latest_main &&
    latest_main.dig("env", "ML_V2_OUTCOME") == "${{ steps.ml_intelligence_v2.outcome }}" &&
    latest_main["run"].include?('echo "ML_INTELLIGENCE_V2_OUTCOME=$ML_V2_OUTCOME" >> "$GITHUB_ENV"')

abort "The status must follow main if publication creates a newer commit" unless
  latest_status && latest_status.dig("with", "script").include?("LATEST_MAIN_SHA") &&
    latest_status.dig("with", "script").include?("[context.sha, latestSha]") &&
    latest_status.dig("with", "script").include?('core.setOutput("status_shas"')
abort "Update Configs status must finish only after cache cleanup" unless
  final_job && final_job["needs"] == %w[collect cleanup] && final_job.dig("permissions", "statuses") == "write" &&
    final_job.dig("steps", 0, "with", "script").include?("process.env.STATUS_SHAS") &&
    final_job.dig("steps", 0, "with", "script").include?("github.rest.repos.createCommitStatus")
abort "Update Configs status must retain a direct link to its Actions run" unless
  workflow_text.include?("target_url: runUrl") && workflow_text.include?("context: \"Update Configs\"")

finalize = YAML.load_file(".github/actions/finalize-update/action.yml")
finalize_steps = finalize.dig("runs", "steps")
upload_steps = finalize_steps.select { |step| step["uses"].to_s.start_with?("actions/upload-artifact@") }
artifact_names = upload_steps.map { |step| step.dig("with", "name").to_s }
artifact_prefix = "ProxyRift • Run #${{ github.run_number }} • "
abort "Run artifacts must use the consistent, readable ProxyRift naming scheme" unless
  artifact_names.length == 6 && artifact_names.all? { |name| name.start_with?(artifact_prefix) } &&
    artifact_names.any? { |name| name.include?("00 Run overview") } &&
    artifact_names.any? { |name| name.include?("01 Light validation") } &&
    artifact_names.any? { |name| name.include?("02 Speed ranking") } &&
    artifact_names.any? { |name| name.include?("03 Observation V2 history") } &&
    artifact_names.any? { |name| name.include?("04 ML Intelligence V2 shadow") } &&
    artifact_names.any? { |name| name.include?("05 Compatibility rejections") }
abort "The report action must retain a compact always-run artifact availability check" unless
  finalize_steps.length == 9 && finalize_steps.any? { |step| step["id"] == "run-artifacts" && step["if"] == "${{ always() }}" }
overview_upload = finalize_steps.find { |step| step["name"] == "Upload run overview" }
compatibility_upload = finalize_steps.find { |step| step["name"] == "Upload compatibility rejection diagnostics" }
run_artifacts = finalize_steps.find { |step| step["id"] == "run-artifacts" }
abort "Run overview and compatibility artifacts must be uploaded only when non-empty" unless
  overview_upload && overview_upload["if"].include?("steps.run-artifacts.outputs.available == 'true'") &&
    compatibility_upload && compatibility_upload["if"].include?("steps.run-artifacts.outputs.compatibility_available == 'true'") &&
    run_artifacts["run"].include?("run-summary.md") && run_artifacts["run"].include?("compatibility-rejections.jsonl")
abort "Speed report validation and artifact preparation must both run when Light succeeds" unless
  finalize_steps.any? { |step| step["name"] == "Verify and prepare speed report" && step["run"].include?("verify_speed_model_summary.py") && step["run"].include?("write_speed_model_artifact.py") }

puts "Update Configs progress status and report artifacts are preserved in a compact stage tree."

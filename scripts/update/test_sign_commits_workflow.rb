require "yaml"

workflow_path = ".github/workflows/sign-commits.yml"
workflow_text = File.read(workflow_path, encoding: "UTF-8")
workflow = YAML.load_file(workflow_path)
triggers = workflow["on"] || workflow[true]
branches = triggers&.dig("push", "branches")
steps = workflow.dig("jobs", "sign", "steps") || []
sign_step = steps.find { |step| step["name"] == "Sign and push commit" }
sign_script = sign_step&.dig("run").to_s

abort "Commit signing must run on every non-main branch" unless
  branches == ["**", "!main"]

abort "Signing workflow must not contain branch-specific execution conditions" if
  steps.any? { |step| step.key?("if") } ||
    workflow_text.include?("github.ref_name") ||
    workflow_text.include?("fix/update-config-lockfile")

abort "Signing workflow must only sign the checked-out commit" unless
  sign_script.include?("git commit --amend --no-edit --reset-author -S") &&
    sign_script.include?("git push --force-with-lease") &&
    !sign_script.include?("git add Cargo.lock")

abort "Signing workflow must retain GPG verification" unless
  sign_script.include?("git verify-commit HEAD") &&
    sign_script.include?("[ultimate]")

puts "Commit signing covers all non-main branches without branch-specific steps."

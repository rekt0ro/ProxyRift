require "yaml"

workflow_path = ".github/workflows/validate.yml"
workflow = YAML.load_file(workflow_path)
triggers = workflow["on"] || workflow[true]
push = triggers&.fetch("push")
pull_request = triggers&.fetch("pull_request")
concurrency = workflow.fetch("concurrency")

abort "Push CI must run only on main; pull-request branches are validated by pull_request" unless
  push && push["branches"] == ["main"]

abort "Pull-request CI must run on synchronize events" unless
  pull_request && pull_request.fetch("types").include?("synchronize")

abort "Push and pull-request filters must cover the same relevant files" unless
  push.fetch("paths") == pull_request.fetch("paths")

abort "CI must cancel stale runs for the same pull request" unless
  concurrency.fetch("group") == "ci-${{ github.event.pull_request.number || github.ref }}" &&
    concurrency.fetch("cancel-in-progress") == true

puts "CI runs once per pull-request update and cancels superseded runs."

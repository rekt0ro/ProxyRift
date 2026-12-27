require "yaml"

workflow_path = ".github/workflows/sign-commits.yml"
workflow = YAML.load_file(workflow_path)
triggers = workflow["on"] || workflow[true]
branches = triggers&.dig("push", "branches")
steps = workflow.dig("jobs", "sign", "steps") || []
sign_step = steps.find { |step| step["name"] == "Sign and push commit" }
sign_script = sign_step&.dig("run").to_s

abort "Commit signing push trigger must include all non-main branches" unless branches == ["**", "!main"]
abort "Signing must ignore signature-only pushes to avoid retriggering itself" unless triggers&.dig("push", "paths") == ["**"]
abort "Signing workflow must skip Dependabot branches" unless workflow.dig("jobs", "sign", "if") == "${{ !startsWith(github.ref, 'refs/heads/dependabot/') }}"

checkout = steps.find { |step| step["uses"].to_s.start_with?("actions/checkout@") }
abort "Signing workflow must pin the latest verified checkout release by full commit SHA" unless checkout && checkout["uses"] == "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1"
expected_checkout_token = "${{ secrets.CORE_PIN_UPDATE_TOKEN }}"
abort "Signing checkout must configure Git's initial branch as main" unless
  checkout && checkout.dig("env", "GIT_CONFIG_COUNT") == "1" && checkout.dig("env", "GIT_CONFIG_KEY_0") == "init.defaultBranch" &&
    checkout.dig("env", "GIT_CONFIG_VALUE_0") == "main"
abort "All non-Dependabot branches must use the owner token" unless checkout && checkout.dig("with", "token") == expected_checkout_token && checkout.dig("with", "persist-credentials") == true

token_guard = steps.find { |step| step["name"] == "Require the owner token for approval-free signing" }
abort "Signing must fail clearly if the owner token is unavailable" unless
  token_guard && token_guard["if"].nil? && token_guard.dig("env", "CORE_PIN_UPDATE_TOKEN") == "${{ secrets.CORE_PIN_UPDATE_TOKEN }}" &&
    token_guard["run"] == 'test -n "$CORE_PIN_UPDATE_TOKEN"' && steps.index(token_guard) < steps.index(checkout)

abort "Signing workflow must have a bounded timeout" unless workflow.dig("jobs", "sign", "timeout-minutes") == 15
abort "Signing workflow must checkout the exact pushed commit" unless checkout.dig("with", "ref") == "${{ github.sha }}"
abort "Signing must preserve the original tree and author" unless
  sign_script.include?(%q{test "$current_sha" = "$PUSHED_SHA"}) && sign_script.include?("original_tree=") &&
    sign_script.include?("original_author=") && sign_script.include?("git rev-parse") && sign_script.include?("git show -s --format=")
abort "Signing must not reset author identity or suppress GPG cleanup diagnostics" unless
  !sign_script.include?("--reset-author") && !sign_script.include?("|| true") && sign_script.include?("gpgconf --kill gpg-agent")
expected_lease = %q{git push --force-with-lease="refs/heads/${branch}:${PUSHED_SHA}"}
abort "Signing must use the pushed SHA as the force-with-lease expectation" unless sign_script.include?(expected_lease)
abort "Signing workflow must only sign the checked-out commit" unless
  sign_script.include?("git commit --amend --no-edit -S") && sign_script.include?("git push --force-with-lease") && !sign_script.include?("git add Cargo.lock")

signature = steps.find { |step| step["id"] == "signature" }
abort "Signing workflow must import the trusted key and check the existing signature in one grouped preparation step" unless
  signature && signature["name"] == "Prepare signing and detect existing signature" &&
    signature.dig("env", "GPG_SIGNING_SUBKEY") == "${{ secrets.GPG_SIGNING_SUBKEY }}" &&
    signature.dig("env", "GPG_SIGNING_PASSPHRASE") == "${{ secrets.GPG_SIGNING_PASSPHRASE }}" &&
    signature["run"].include?("gpg --batch --import") && signature["run"].include?("gpg --batch --check-trustdb") &&
    signature["run"].include?("git verify-commit HEAD") && signature["run"].include?("[ultimate]") &&
    signature["run"].include?('already-signed=true') && signature["run"].include?('already-signed=false') &&
    steps.index(signature) < steps.index(sign_step) && sign_step["if"] == "steps.signature.outputs.already-signed != 'true'"
abort "Signing workflow must retain GPG verification" unless sign_script.include?("git verify-commit HEAD") && sign_script.include?("[ultimate]")

puts "Commit signing uses owner credentials for all non-Dependabot branches and skips Dependabot."

require "yaml"

workflow_path = ".github/workflows/validate.yml"
workflow = YAML.load_file(workflow_path)
steps = workflow.dig("jobs", "validate", "steps") || []
install = steps.find { |step| step["name"] == "Install cargo-unmaintained" }
scan = steps.find { |step| step["name"] == "Report unmaintained Cargo dependencies" }
edition_audit = steps.find { |step| step["name"] == "Audit Rust 2024 edition migration" }

abort "CI must run the Rust 2024 migration audit across all targets" unless
  edition_audit &&
    edition_audit["shell"] == "bash" &&
    edition_audit["run"].include?("cargo fix --edition --all-targets --allow-dirty --allow-staged") &&
    edition_audit["run"].include?("git diff -- Cargo.toml src")

abort "CI must install the pinned cargo-unmaintained release with its lockfile" unless
  install &&
    install["env"] == { "CARGO_INSTALL_ROOT" => "${{ runner.temp }}/cargo-tools" } &&
    install["env"] == { "CARGO_INSTALL_ROOT" => "${{ runner.temp }}/cargo-tools", "RUST_TOOLCHAIN_VERSION" => "${{ steps.rust-toolchain.outputs.version }}" } &&
    install["run"].include?('cargo "+$RUST_TOOLCHAIN_VERSION" install --locked --version 2.1.0 cargo-unmaintained') &&
    install["run"].include?('echo "$CARGO_INSTALL_ROOT/bin" >> "$GITHUB_PATH"')

abort "The unmaintained dependency scan must use the read-only workflow token via a temporary file" unless
  scan &&
    scan["env"] == { "CARGO_UNMAINTAINED_GITHUB_TOKEN" => "${{ github.token }}" } &&
    scan["shell"] == "bash" &&
    scan["run"].include?('token_path="$RUNNER_TEMP/cargo-unmaintained-github-token"') &&
    scan["run"].include?('trap \'rm -f "$token_path"\' EXIT') &&
    scan["run"].include?('chmod 600 "$token_path"') &&
    scan["run"].include?('GITHUB_TOKEN_PATH="$token_path" cargo unmaintained --all-targets --no-exit-code --tree --color never') &&
    scan["if"].nil? &&
    scan["continue-on-error"].nil?

abort "The maintenance scanner must run after installation and before the normal Cargo validation" unless
  steps.index(install) < steps.index(scan) &&
    steps.index(scan) < steps.index(steps.find { |step| step["name"] == "Verify Cargo.lock" })

permissions = workflow["permissions"]
abort "Maintenance scanning must retain read-only workflow permissions" unless
  permissions == { "contents" => "read" }

puts "CI runs a pinned, non-blocking unmaintained dependency report while preserving scanner failure visibility."

require "yaml"

workflow = YAML.load_file(".github/workflows/validate.yml")
steps = workflow.dig("jobs", "validate", "steps") || []
audit_step = steps.find { |step| step["name"] == "Audit dependencies" }
prepare_step = steps.find { |step| step["name"] == "Prepare validation" }
audit = YAML.load_file(".github/actions/prepare-cargo-audit/action.yml")
audit_steps = audit.dig("runs", "steps")

abort "CI must run the grouped Cargo dependency audit action" unless
  audit_step && audit_step["uses"] == "./.github/actions/prepare-cargo-audit" &&
    audit_step.dig("with", "rust_version") == "${{ steps.prepare-validation.outputs.rust_version }}" &&
    audit_step.dig("with", "github_token") == "${{ github.token }}" &&
    prepare_step && prepare_step["uses"] == "./.github/actions/prepare-validation"

cache_date = audit_steps.find { |step| step["name"] == "Determine audit cache date" }
cache_restore = audit_steps.find { |step| step["name"] == "Restore audit data cache" }
binary_restore = audit_steps.find { |step| step["name"] == "Restore audit binary cache" }
install = audit_steps.find { |step| step["name"] == "Install cargo-unmaintained" }
add_path = audit_steps.find { |step| step["name"] == "Add audit binary to PATH" }
binary_save = audit_steps.find { |step| step["name"] == "Save audit binary cache" }
scan = audit_steps.find { |step| step["name"] == "Report unmaintained Cargo dependencies" }
cache_save = audit_steps.find { |step| step["name"] == "Save audit data cache" }

cache_path = "~/.cache/cargo-unmaintained"
cache_key = "${{ runner.os }}-${{ runner.arch }}-cargo-unmaintained-v2-2.1.0-${{ steps.cache-date.outputs.date }}"
binary_cache_path = "${{ runner.temp }}/cargo-tools/bin/cargo-unmaintained"
binary_cache_key = "${{ runner.os }}-${{ runner.arch }}-cargo-unmaintained-bin-2.1.0-${{ inputs.rust_version }}"

abort "Cargo audit must use a daily, versioned data cache" unless
  cache_date && cache_date["id"] == "cache-date" && cache_date["run"].include?('date=$(date -u +%Y%m%d)') &&
    cache_restore && cache_restore["id"] == "data-cache" &&
    cache_restore["uses"] == "actions/cache/restore@55cc8345863c7cc4c66a329aec7e433d2d1c52a9" &&
    cache_restore.dig("with", "path") == cache_path && cache_restore.dig("with", "key") == cache_key &&
    cache_restore.dig("with", "restore-keys").include?("cargo-unmaintained-v2-2.1.0-") &&
    cache_save && cache_save["uses"] == "actions/cache/save@55cc8345863c7cc4c66a329aec7e433d2d1c52a9" &&
    cache_save["if"] == "steps.data-cache.outputs.cache-hit != 'true'" &&
    cache_save.dig("with", "path") == cache_path && cache_save.dig("with", "key") == cache_key

abort "Cargo audit must cache its pinned binary by OS, architecture, and Rust version" unless
  binary_restore && binary_restore["id"] == "binary-cache" &&
    binary_restore["uses"] == "actions/cache/restore@55cc8345863c7cc4c66a329aec7e433d2d1c52a9" &&
    binary_restore.dig("with", "path") == binary_cache_path && binary_restore.dig("with", "key") == binary_cache_key &&
    binary_save && binary_save["uses"] == "actions/cache/save@55cc8345863c7cc4c66a329aec7e433d2d1c52a9" &&
    binary_save["if"] == "steps.binary-cache.outputs.cache-hit != 'true'" && binary_save["continue-on-error"] == true &&
    binary_save.dig("with", "path") == binary_cache_path && binary_save.dig("with", "key") == binary_cache_key &&
    add_path && add_path["run"].include?('echo "$RUNNER_TEMP/cargo-tools/bin" >> "$GITHUB_PATH"')

abort "Cargo audit must install only on a binary-cache miss with the pinned Rust toolchain" unless
  install && install["if"] == "steps.binary-cache.outputs.cache-hit != 'true'" &&
    install.dig("env", "CARGO_INSTALL_ROOT") == "${{ runner.temp }}/cargo-tools" &&
    install.dig("env", "CARGO_TARGET_DIR") == "target/cargo-unmaintained" &&
    install.dig("env", "RUST_TOOLCHAIN_VERSION") == "${{ inputs.rust_version }}" &&
    install["run"] == 'cargo "+$RUST_TOOLCHAIN_VERSION" install --locked --version 2.1.0 cargo-unmaintained'

abort "Dependency report must use a temporary token file and preserve the non-blocking scan flags" unless
  scan && scan.dig("env", "CARGO_UNMAINTAINED_GITHUB_TOKEN") == "${{ inputs.github_token }}" &&
    scan["shell"] == "bash" && scan["run"].include?('token_path="$RUNNER_TEMP/cargo-unmaintained-github-token"') &&
    scan["run"].include?('trap \'rm -f "$token_path"\' EXIT') && scan["run"].include?('chmod 600 "$token_path"') &&
    scan["run"].include?('GITHUB_TOKEN_PATH="$token_path" cargo unmaintained --all-targets --no-exit-code --tree --color never') &&
    scan["if"].nil? && scan["continue-on-error"].nil?

abort "Cargo audit operations must remain in their original cache/install/report order" unless
  audit_steps.index(cache_date) < audit_steps.index(cache_restore) && audit_steps.index(cache_restore) < audit_steps.index(binary_restore) &&
    audit_steps.index(binary_restore) < audit_steps.index(install) && audit_steps.index(install) < audit_steps.index(add_path) &&
    audit_steps.index(add_path) < audit_steps.index(binary_save) && audit_steps.index(binary_save) < audit_steps.index(scan) &&
    audit_steps.index(scan) < audit_steps.index(cache_save)

abort "Maintenance scanning must retain read-only workflow permissions" unless workflow["permissions"] == { "contents" => "read" }

metadata = File.read("Cargo.toml")
ignore_match = metadata.match(/^\[workspace\.metadata\.unmaintained\]\s*\nignore\s*=\s*\[(.*?)\]/m)
abort "The scanner must narrowly ignore the generated windows-rs target crates" unless ignore_match
ignored_packages = ignore_match[1].scan(/"([^"]+)"/).flatten
expected_ignored_packages = %w[windows-targets windows_aarch64_gnullvm windows_aarch64_msvc windows_i686_gnu windows_i686_gnullvm windows_i686_msvc windows_x86_64_gnu windows_x86_64_gnullvm windows_x86_64_msvc]
abort "The scanner ignore list must match only the generated windows-rs target crates" unless ignored_packages == expected_ignored_packages && !ignored_packages.include?("cfg-if")

puts "CI runs a pinned, non-blocking unmaintained dependency report with a narrow windows-rs exception."

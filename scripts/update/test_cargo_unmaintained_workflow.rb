require "yaml"

workflow_path = ".github/workflows/validate.yml"
workflow = YAML.load_file(workflow_path)
steps = workflow.dig("jobs", "validate", "steps") || []
cache_date = steps.find { |step| step["name"] == "Determine cargo-unmaintained cache date" }
cache_restore = steps.find { |step| step["name"] == "Restore cargo-unmaintained data cache" }
binary_restore = steps.find { |step| step["name"] == "Restore cargo-unmaintained binary cache" }
install = steps.find { |step| step["name"] == "Install cargo-unmaintained" }
add_path = steps.find { |step| step["name"] == "Add cargo-unmaintained to PATH" }
binary_save = steps.find { |step| step["name"] == "Save cargo-unmaintained binary cache" }
scan = steps.find { |step| step["name"] == "Report unmaintained Cargo dependencies" }
cache_save = steps.find { |step| step["name"] == "Save cargo-unmaintained data cache" }

cache_path = "~/.cache/cargo-unmaintained"
cache_key = "${{ runner.os }}-${{ runner.arch }}-cargo-unmaintained-v2-2.1.0-${{ steps.cargo-unmaintained-cache-date.outputs.date }}"
binary_cache_path = "${{ runner.temp }}/cargo-tools/bin/cargo-unmaintained"
binary_cache_key = "${{ runner.os }}-${{ runner.arch }}-cargo-unmaintained-bin-2.1.0-${{ steps.rust-toolchain.outputs.version }}"

abort "CI must persist cargo-unmaintained's 30-day on-disk metadata cache between runs" unless
  cache_date &&
    cache_date["id"] == "cargo-unmaintained-cache-date" &&
    cache_date["shell"] == "bash" &&
    cache_date["run"].include?('date=$(date -u +%Y%m%d)') &&
    cache_restore &&
    cache_restore["id"] == "cargo-unmaintained-cache-restore" &&
    cache_restore["uses"] == "actions/cache/restore@55cc8345863c7cc4c66a329aec7e433d2d1c52a9" &&
    cache_restore["with"] == {
      "path" => cache_path,
      "key" => cache_key,
      "restore-keys" => "${{ runner.os }}-${{ runner.arch }}-cargo-unmaintained-v2-2.1.0-\n"
    } &&
    cache_save &&
    cache_save["uses"] == "actions/cache/save@55cc8345863c7cc4c66a329aec7e433d2d1c52a9" &&
    cache_save["if"] == "steps.cargo-unmaintained-cache-restore.outputs.cache-hit != 'true'" &&
    cache_save["with"] == {
      "path" => cache_path,
      "key" => cache_key
    }

abort "CI must cache the pinned cargo-unmaintained binary for the selected OS, architecture, and Rust toolchain" unless
  binary_restore &&
    binary_restore["id"] == "cargo-unmaintained-binary-cache-restore" &&
    binary_restore["uses"] == "actions/cache/restore@55cc8345863c7cc4c66a329aec7e433d2d1c52a9" &&
    binary_restore["with"] == {
      "path" => binary_cache_path,
      "key" => binary_cache_key
    } &&
    binary_save &&
    binary_save["uses"] == "actions/cache/save@55cc8345863c7cc4c66a329aec7e433d2d1c52a9" &&
    binary_save["if"] == "steps.cargo-unmaintained-binary-cache-restore.outputs.cache-hit != 'true'" &&
    binary_save["continue-on-error"] == true &&
    binary_save["with"] == {
      "path" => binary_cache_path,
      "key" => binary_cache_key
    } &&
    add_path &&
    add_path["shell"] == "bash" &&
    add_path["run"].include?('echo "$RUNNER_TEMP/cargo-tools/bin" >> "$GITHUB_PATH"')

install_script = install&.fetch("run", "") || ""
abort "CI must install the pinned cargo-unmaintained release only on a binary-cache miss" unless
  install &&
    install["if"] == "steps.cargo-unmaintained-binary-cache-restore.outputs.cache-hit != 'true'" &&
    install["env"] == {
      "CARGO_INSTALL_ROOT" => "${{ runner.temp }}/cargo-tools",
      "CARGO_TARGET_DIR" => "target/cargo-unmaintained",
      "RUST_TOOLCHAIN_VERSION" => "${{ steps.rust-toolchain.outputs.version }}"
    } &&
    install_script == 'cargo "+$RUST_TOOLCHAIN_VERSION" install --locked --version 2.1.0 cargo-unmaintained'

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

abort "The maintenance scanner must run after its caches are restored and installed tools are available" unless
  steps.index(cache_date) < steps.index(cache_restore) &&
    steps.index(cache_restore) < steps.index(binary_restore) &&
    steps.index(binary_restore) < steps.index(install) &&
    steps.index(install) < steps.index(add_path) &&
    steps.index(add_path) < steps.index(binary_save) &&
    steps.index(binary_save) < steps.index(scan) &&
    steps.index(scan) < steps.index(cache_save) &&
    steps.index(cache_save) < steps.index(steps.find { |step| step["name"] == "Verify Cargo.lock" })

permissions = workflow["permissions"]
abort "Maintenance scanning must retain read-only workflow permissions" unless
  permissions == { "contents" => "read" }

abort "The temporary dependency refresh command must not remain in CI" if
  steps.any? { |step| step["name"] == "Refresh pinned async dependency" }

metadata = File.read("Cargo.toml")
ignore_match = metadata.match(/^\[workspace\.metadata\.unmaintained\]\s*\nignore\s*=\s*\[(.*?)\]/m)
abort "The scanner must narrowly ignore the generated windows-rs target crates" unless ignore_match

ignored_packages = ignore_match[1].scan(/"([^"]+)"/).flatten
expected_ignored_packages = %w[
  windows-targets
  windows_aarch64_gnullvm
  windows_aarch64_msvc
  windows_i686_gnu
  windows_i686_gnullvm
  windows_i686_msvc
  windows_x86_64_gnu
  windows_x86_64_gnullvm
  windows_x86_64_msvc
]
abort "The scanner ignore list must match only the generated windows-rs target crates" unless
  ignored_packages == expected_ignored_packages &&
    !ignored_packages.include?("cfg-if")

puts "CI runs a pinned, non-blocking unmaintained dependency report with a narrow windows-rs exception."

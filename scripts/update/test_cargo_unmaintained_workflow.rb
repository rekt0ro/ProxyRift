require "yaml"

workflow_path = ".github/workflows/validate.yml"
workflow = YAML.load_file(workflow_path)
steps = workflow.dig("jobs", "validate", "steps") || []
cache_date = steps.find { |step| step["name"] == "Determine cargo-unmaintained cache date" }
cache_restore = steps.find { |step| step["name"] == "Restore cargo-unmaintained data cache" }
install = steps.find { |step| step["name"] == "Install cargo-unmaintained" }
scan = steps.find { |step| step["name"] == "Report unmaintained Cargo dependencies" }
cache_save = steps.find { |step| step["name"] == "Save cargo-unmaintained data cache" }

cache_path = "~/.cache/cargo-unmaintained"
cache_key = "${{ runner.os }}-${{ runner.arch }}-cargo-unmaintained-v2-2.1.0-${{ steps.cargo-unmaintained-cache-date.outputs.date }}"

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

install_script = install&.fetch("run", "") || ""
abort "CI must install the pinned cargo-unmaintained release with its lockfile and repository Rust toolchain" unless
  install &&
    install["env"] == {
      "CARGO_INSTALL_ROOT" => "${{ runner.temp }}/cargo-tools",
      "CARGO_TARGET_DIR" => "target/cargo-unmaintained",
      "RUST_TOOLCHAIN_VERSION" => "${{ steps.rust-toolchain.outputs.version }}"
    } &&
    install_script.include?('export PATH="$CARGO_INSTALL_ROOT/bin:$PATH"') &&
    install_script.include?('cargo "+$RUST_TOOLCHAIN_VERSION" install --locked --version 2.1.0 cargo-unmaintained') &&
    install_script.index('export PATH="$CARGO_INSTALL_ROOT/bin:$PATH"') < install_script.index('cargo "+$RUST_TOOLCHAIN_VERSION" install --locked --version 2.1.0 cargo-unmaintained') &&
    install_script.include?('echo "$CARGO_INSTALL_ROOT/bin" >> "$GITHUB_PATH"')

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
  steps.index(cache_date) < steps.index(cache_restore) &&
    steps.index(cache_restore) < steps.index(install) &&
    steps.index(install) < steps.index(scan) &&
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

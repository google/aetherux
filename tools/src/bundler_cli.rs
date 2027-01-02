// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Command-line parsing and `--help`.

/// What the command line asked for. `parse_cli_args` fills in the defaults.
pub(super) struct CliOptions {
    /// Source directory (`--src`, or `--input-dir`, which wins).
    pub(super) src_dir: String,
    /// Output directory (`--dist`).
    pub(super) dist_dir: String,
    /// `--target`: `all`, `web`, `android`, `ios`, or `flutter`.
    pub(super) target_platform: String,
    /// `--mode`.
    pub(super) exec_mode: String,
    /// `--bundle`.
    pub(super) generate_bundle: bool,
    /// `--clean` / `--force`: wipe `dist/` first.
    pub(super) clean_dist: bool,
    /// `--clean` / `--force`: ignore the incremental cache.
    pub(super) force_rebuild: bool,
    /// `--bundle-id`.
    pub(super) bundle_id: String,
    /// `--version`.
    pub(super) version: String,
    /// `--manifests-dir`.
    pub(super) manifests_dir_opt: Option<String>,
    /// `--bundles-dir`.
    pub(super) bundles_dir_opt: Option<String>,
    /// `--kt-compiler`.
    pub(super) kt_compiler_bin_opt: Option<String>,
    /// `--native-view-stager`.
    pub(super) native_view_stager_opt: Option<String>,
    /// `--profile`.
    pub(super) cli_profile_opt: Option<String>,
    /// `--log-level`.
    pub(super) cli_log_level_opt: Option<String>,
    /// `--scripting`.
    pub(super) cli_scripting_opt: Option<String>,
    /// `--no-audit` / `--no-layout-audit`: skip the headless multi-viewport layout/tier/a11y
    /// audit.
    pub(super) cli_no_audit: bool,
    /// `--audit-viewports`: comma-separated viewport presets or `WxH[@scale][:dark][:rtl]` specs.
    pub(super) cli_audit_viewports_opt: Option<String>,
    /// `--distribution` (or `AETHER_DISTRIBUTION`): `default`, or `store` for an app store build,
    /// which applies `sandbox.external_routes.store`.
    pub(super) distribution: aether_common::app_policy::Distribution,
    /// `--base-path` (or `AETHER_BASE_PATH`): overrides the app config's
    /// `base_path`, for building one app for different hosts.
    pub(super) cli_base_path_opt: Option<String>,
    /// `--url-style` (or `AETHER_URL_STYLE`): overrides `url_style`
    /// (`clean` / `html`).
    pub(super) cli_url_style_opt: Option<String>,
    /// Where the app's web runtime comes from (`--runtime-dir`, `--esbuild`,
    /// `--runtime-src`).
    pub(super) runtime_source: super::bundler_runtime::RuntimeSource,
    /// `--runtime-only`: build the app's web runtime into `dist/` and stop
    /// (the development server's runtime).
    pub(super) runtime_only: bool,
}

/// Parses `args` (`argv`, program name first). `Ok(None)` means `--help` was printed
/// and the bundler should exit. Unknown flags are skipped.
pub(super) fn parse_cli_args(
    args: &[String],
) -> Result<Option<CliOptions>, Box<dyn std::error::Error>> {
    let mut src_dir = "./src".to_string();
    let mut dist_dir = "./dist".to_string();
    let mut target_platform = "all".to_string();
    let mut exec_mode = "lazy".to_string();
    let mut generate_bundle = true;
    let mut clean_dist = false;
    let mut force_rebuild = false;

    let mut input_dir_opt: Option<String> = None;
    let mut _output_file_opt: Option<String> = None;
    let mut bundle_id = "default_bundle".to_string();
    let mut version = "1.0.0".to_string();
    let mut _manifest_pattern_opt: Option<String> = None;
    let mut manifests_dir_opt: Option<String> = None;
    let mut _bundle_pattern_opt: Option<String> = None;
    let mut bundles_dir_opt: Option<String> = None;
    let mut kt_compiler_bin_opt: Option<String> = None;
    let mut native_view_stager_opt: Option<String> = None;
    let mut cli_profile_opt: Option<String> = None;
    let mut cli_log_level_opt: Option<String> = None;
    let mut cli_scripting_opt: Option<String> = None;
    let mut cli_no_audit = false;
    let mut cli_audit_viewports_opt: Option<String> = None;
    let mut distribution_opt: Option<String> =
        std::env::var("AETHER_DISTRIBUTION").ok().filter(|v| !v.trim().is_empty());
    let mut cli_base_path_opt: Option<String> = std::env::var("AETHER_BASE_PATH").ok();
    let mut cli_url_style_opt: Option<String> =
        std::env::var("AETHER_URL_STYLE").ok().filter(|v| !v.trim().is_empty());
    let mut runtime_source = super::bundler_runtime::RuntimeSource::default();
    let mut runtime_only = false;

    let mut i = 1;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "--distribution" {
            if i + 1 < args.len() {
                distribution_opt = Some(args[i + 1].clone());
                i += 2;
                continue;
            } else {
                return Err("Missing value for --distribution".into());
            }
        } else if let Some(stripped) = arg.strip_prefix("--distribution=") {
            distribution_opt = Some(stripped.to_string());
            i += 1;
            continue;
        } else if arg == "--base-path" || arg == "--url-style" {
            let Some(value) = args.get(i + 1) else {
                return Err(format!("Missing value for {arg}").into());
            };
            if arg == "--base-path" {
                cli_base_path_opt = Some(value.clone());
            } else {
                cli_url_style_opt = Some(value.clone());
            }
            i += 2;
            continue;
        } else if let Some(stripped) = arg.strip_prefix("--base-path=") {
            cli_base_path_opt = Some(stripped.to_string());
            i += 1;
            continue;
        } else if let Some(stripped) = arg.strip_prefix("--url-style=") {
            cli_url_style_opt = Some(stripped.to_string());
            i += 1;
            continue;
        } else if arg == "--profile" {
            if i + 1 < args.len() {
                cli_profile_opt = Some(args[i + 1].clone());
                i += 2;
                continue;
            } else {
                return Err("Missing value for --profile".into());
            }
        } else if let Some(stripped) = arg.strip_prefix("--profile=") {
            cli_profile_opt = Some(stripped.to_string());
            i += 1;
            continue;
        } else if arg == "--log-level" {
            if i + 1 < args.len() {
                cli_log_level_opt = Some(args[i + 1].clone());
                i += 2;
                continue;
            } else {
                return Err("Missing value for --log-level".into());
            }
        } else if let Some(stripped) = arg.strip_prefix("--log-level=") {
            cli_log_level_opt = Some(stripped.to_string());
            i += 1;
            continue;
        } else if arg == "--scripting" {
            if i + 1 < args.len() {
                cli_scripting_opt = Some(args[i + 1].clone());
                i += 2;
                continue;
            } else {
                return Err("Missing value for --scripting".into());
            }
        } else if let Some(stripped) = arg.strip_prefix("--scripting=") {
            cli_scripting_opt = Some(stripped.to_string());
            i += 1;
            continue;
        } else if arg == "--audit-viewports" {
            if i + 1 < args.len() {
                cli_audit_viewports_opt = Some(args[i + 1].clone());
                i += 2;
                continue;
            } else {
                return Err("Missing value for --audit-viewports".into());
            }
        } else if let Some(stripped) = arg.strip_prefix("--audit-viewports=") {
            cli_audit_viewports_opt = Some(stripped.to_string());
            i += 1;
            continue;
        }

        match args[i].as_str() {
            "--runtime-dir" | "--esbuild" | "--runtime-src" | "--native-view-plugins" => {
                let Some(value) = args.get(i + 1) else {
                    return Err(format!("Missing value for {}", args[i]).into());
                };
                let path = Some(std::path::PathBuf::from(value));
                match args[i].as_str() {
                    "--runtime-dir" => runtime_source.prebuilt_dir = path,
                    "--esbuild" => runtime_source.esbuild = path,
                    "--native-view-plugins" => runtime_source.package_plugins = path,
                    _ => runtime_source.runtime_src = path,
                }
                i += 2;
            }
            "--runtime-only" => {
                runtime_only = true;
                i += 1;
            }
            "--kt-compiler" => {
                if i + 1 < args.len() {
                    kt_compiler_bin_opt = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    return Err("Missing value for --kt-compiler".into());
                }
            }
            "--native-view-stager" => {
                if i + 1 < args.len() {
                    native_view_stager_opt = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    return Err("Missing value for --native-view-stager".into());
                }
            }
            "--src" | "-s" => {
                if i + 1 < args.len() {
                    src_dir = args[i + 1].clone();
                    i += 2;
                } else {
                    return Err("Missing value for --src".into());
                }
            }
            "--dist" | "-d" => {
                if i + 1 < args.len() {
                    dist_dir = args[i + 1].clone();
                    i += 2;
                } else {
                    return Err("Missing value for --dist".into());
                }
            }
            "--target" | "-t" => {
                if i + 1 < args.len() {
                    target_platform = args[i + 1].clone();
                    i += 2;
                } else {
                    return Err("Missing value for --target".into());
                }
            }
            "--mode" | "-m" => {
                if i + 1 < args.len() {
                    exec_mode = args[i + 1].clone();
                    i += 2;
                } else {
                    return Err("Missing value for --mode".into());
                }
            }
            "--bundle" => {
                if i + 1 < args.len() {
                    generate_bundle = args[i + 1].parse().unwrap_or(true);
                    i += 2;
                } else {
                    generate_bundle = true;
                    i += 1;
                }
            }
            "--clean" | "-c" => {
                if i + 1 < args.len() && (args[i + 1] == "true" || args[i + 1] == "false") {
                    clean_dist = args[i + 1].parse().unwrap_or(true);
                    force_rebuild = clean_dist;
                    i += 2;
                } else {
                    clean_dist = true;
                    force_rebuild = true;
                    i += 1;
                }
            }
            "--force" | "-f" => {
                clean_dist = true;
                force_rebuild = true;
                i += 1;
            }
            "--direct-pb-emitter" => {
                if i + 1 < args.len() && (args[i + 1] == "true" || args[i + 1] == "false") {
                    let enabled: bool = args[i + 1].parse().unwrap_or(true);
                    std::env::set_var("AETHER_DIRECT_PB_EMITTER", if enabled { "1" } else { "0" });
                    i += 2;
                } else {
                    std::env::set_var("AETHER_DIRECT_PB_EMITTER", "1");
                    i += 1;
                }
            }
            "--input-dir" | "-i" => {
                if i + 1 < args.len() {
                    input_dir_opt = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    return Err("Missing value for --input-dir".into());
                }
            }
            "--output" | "-o" => {
                if i + 1 < args.len() {
                    _output_file_opt = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    return Err("Missing value for --output".into());
                }
            }
            "--bundle-id" => {
                if i + 1 < args.len() {
                    bundle_id = args[i + 1].clone();
                    i += 2;
                } else {
                    return Err("Missing value for --bundle-id".into());
                }
            }
            "--version" | "-v" => {
                if i + 1 < args.len() {
                    version = args[i + 1].clone();
                    i += 2;
                } else {
                    return Err("Missing value for --version".into());
                }
            }
            "--manifest-name" | "--manifest-pattern" => {
                if i + 1 < args.len() {
                    _manifest_pattern_opt = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    return Err("Missing value for --manifest-name".into());
                }
            }
            "--manifests-dir" => {
                if i + 1 < args.len() {
                    manifests_dir_opt = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    return Err("Missing value for --manifests-dir".into());
                }
            }
            "--bundle-name" | "--bundle-pattern" => {
                if i + 1 < args.len() {
                    _bundle_pattern_opt = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    return Err("Missing value for --bundle-name".into());
                }
            }
            "--bundles-dir" => {
                if i + 1 < args.len() {
                    bundles_dir_opt = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    return Err("Missing value for --bundles-dir".into());
                }
            }
            "--no-audit" | "--no-layout-audit" => {
                cli_no_audit = true;
                i += 1;
            }
            "--help" | "-h" => {
                print_help();
                return Ok(None);
            }
            _ => {
                i += 1;
            }
        }
    }

    if let Some(inp) = input_dir_opt {
        src_dir = inp;
    }
    // An unknown distribution fails the build: guessing could ship a store build with the wider
    // development policy.
    let distribution = match distribution_opt {
        Some(value) => aether_common::app_policy::Distribution::parse(&value)
            .map_err(|e| format!("--distribution: {e}"))?,
        None => aether_common::app_policy::Distribution::Default,
    };

    Ok(Some(CliOptions {
        src_dir,
        dist_dir,
        target_platform,
        exec_mode,
        generate_bundle,
        clean_dist,
        force_rebuild,
        bundle_id,
        version,
        manifests_dir_opt,
        bundles_dir_opt,
        kt_compiler_bin_opt,
        native_view_stager_opt,
        cli_profile_opt,
        cli_log_level_opt,
        cli_scripting_opt,
        cli_no_audit,
        cli_audit_viewports_opt,
        distribution,
        cli_base_path_opt,
        cli_url_style_opt,
        runtime_source,
        runtime_only,
    }))
}

pub(super) fn print_help() {
    println!(
        r#"
AetherUX Unified Application Builder (`bin/aether build`)

Usage:
  bin/aether build [options]

Options:
  -s, --src <dir>       Source root directory (default: ./src)
  -d, --dist <dir>      Target distribution output directory (default: ./dist)
  -t, --target <target> Target platforms to compile: mobile, web, flutter, all (default: all)
  -m, --mode <mode>     Execution mode: lazy, interactive, static (default: lazy)
      --scripting <value>        Override the app config's `scripting` (enabled / disabled)
      --distribution <value>     default, or store for an App Store / Play build: applies
                                 `sandbox.external_routes.store` (also AETHER_DISTRIBUTION)
      --no-audit, --no-layout-audit  Skip headless multi-viewport layout/tier/a11y audit
      --audit-viewports <list>   Comma-separated audit viewport presets or WxH[@scale][:dark][:rtl]
      --base-path <path>         Override the app config's `base_path`: the path the app's routes
                                 and assets live under on its host (also AETHER_BASE_PATH)
      --url-style <style>        clean (default) or html: link and show routes as <route>.html,
                                 for a plain static host (also AETHER_URL_STYLE)
      --bundle <bool>            Generate production RAM bundle in _aether/bundles (default: true)
      --manifest-name <pattern>  Layout manifest output filename pattern (default: layout_manifest)
      --manifests-dir <dir>      Layout manifest output directory (default: _aether/manifests)
      --bundle-name <pattern>    Bundle output filename pattern (default: {{name}}_{{version}}.pb)
      --bundles-dir <dir>        Bundle output directory (default: _aether/bundles)
      --runtime-dir <dir>        Use the app's prebuilt web runtime (aether_runtime_builder build)
      --esbuild <path>           esbuild for building the app's web runtime (also ESBUILD_BIN)
      --runtime-src <dir>        The web runtime's sources, client/web/runtime/src (also
                                 AETHER_RUNTIME_SRC)
      --native-view-plugins <file>  The web runtime plugins that native view packages need
                                 (native_view_packages.py web-plugins; default: the
                                 native_views.json already staged in dist/)
      --runtime-only             Build only the app's web runtime into dist/ (the dev server's)
  -c, --clean <bool>             Clean target dist directory before building (default: true)
  -h, --help                     Print this help message
"#
    );
}

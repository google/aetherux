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

use std::fs::File;
use std::io::Write;

const USAGE: &str = "Usage: aether_compiler_cli --input <file.tsx> [--output <file.pb>] \
[--render-png <file.png>] [--viewport <WxH>] [--density <f>] [--assets-dir <dir>] \
[--dark] [--rtl] [--resolve-dir <dir>] [--profile parity|strict|permissive] \
[--scripting enabled|disabled] [--component-library <spec> ...] [--state <state.json> | --mock]\n\
       aether_compiler_cli --input <module.ts> --emit-script <file.js> --global <name> \
[--resolve-dir <dir>]";

/// `--emit-script`: the module at `input` as one script that sets
/// `globalThis.<global>` to its default export.
fn emit_script(
    input: &str,
    output: &str,
    global: &str,
    resolve_dir: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    if !aether_compiler::is_script_global(global) {
        eprintln!("--global must be an identifier such as __my_rules__, got '{global}'\n{USAGE}");
        std::process::exit(1);
    }
    let resolve_dir = (!resolve_dir.is_empty()).then(|| std::path::Path::new(resolve_dir));
    let mut sink = aether_compiler::DiagnosticSink::new();
    let script = aether_compiler::compile_script(
        std::path::Path::new(input),
        resolve_dir,
        global,
        &aether_compiler::DiskFileResolver,
        &mut sink,
    );
    if !sink.is_empty() {
        eprintln!("{}", sink.to_text());
    }
    match script {
        Ok(js) => {
            std::fs::write(output, js).map_err(|e| format!("cannot write {output}: {e}"))?;
            println!("[AetherCompilerCLI] Wrote script {output}");
            Ok(())
        }
        Err(e) => {
            eprintln!("[AetherCompilerCLI Error] Script compilation failed: {e}");
            std::process::exit(1);
        }
    }
}

/// The value following `args[i]` (a `--flag`), or a usage error when the flag is last.
fn value_of<'a>(args: &'a [String], i: usize) -> Result<&'a str, String> {
    args.get(i + 1)
        .map(String::as_str)
        .ok_or_else(|| format!("{} requires a value\n{}", args[i], USAGE))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();

    let mut input_path = "";
    let mut output_path = "";
    let mut emit_script_path = "";
    let mut global_name = "";
    let mut render_png_path = "";
    let mut viewport_str = "";
    let mut density_str = "";
    let mut assets_dirs: Vec<std::path::PathBuf> = Vec::new();
    let mut is_dark_mode = false;
    let mut is_rtl = false;
    let mut resolve_dir = "";
    let mut state_path = "";
    let mut use_mock = false;
    let mut profile_str = "parity";
    let mut scripting_enabled = true;
    let mut component_libraries: Option<Vec<String>> = None;

    let value_of = |i: usize| -> &str {
        value_of(&args, i).unwrap_or_else(|msg| {
            eprintln!("{}", msg);
            std::process::exit(1)
        })
    };

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--input" => input_path = value_of(i),
            "--output" => output_path = value_of(i),
            "--emit-script" => emit_script_path = value_of(i),
            "--global" => global_name = value_of(i),
            "--render-png" => render_png_path = value_of(i),
            "--viewport" => viewport_str = value_of(i),
            "--density" => density_str = value_of(i),
            "--assets-dir" => assets_dirs.push(std::path::PathBuf::from(value_of(i))),
            "--dark" => {
                is_dark_mode = true;
                i += 1;
                continue;
            }
            "--rtl" => {
                is_rtl = true;
                i += 1;
                continue;
            }
            "--resolve-dir" => resolve_dir = value_of(i),
            "--profile" => profile_str = value_of(i),
            "--scripting" => {
                scripting_enabled = match value_of(i) {
                    "enabled" | "true" => true,
                    "disabled" | "false" => false,
                    other => {
                        eprintln!("Unknown --scripting value: {other}\n{USAGE}");
                        std::process::exit(1);
                    }
                }
            }
            "--state" => state_path = value_of(i),
            "--component-library" => {
                component_libraries.get_or_insert_with(Vec::new).push(value_of(i).to_owned())
            }
            "--mock" => {
                use_mock = true;
                i += 1;
                continue;
            }
            other => {
                eprintln!("Unknown argument: {}\n{}", other, USAGE);
                std::process::exit(1);
            }
        }
        i += 2;
    }

    if !input_path.is_empty() && !emit_script_path.is_empty() {
        return emit_script(input_path, emit_script_path, global_name, resolve_dir);
    }

    if input_path.is_empty() || (output_path.is_empty() && render_png_path.is_empty()) {
        eprintln!("{}", USAGE);
        std::process::exit(1);
    }

    let resolve_dir_opt = if resolve_dir.is_empty() { None } else { Some(resolve_dir) };

    // Read the input and everything it imports up front, so the timed compile
    // does no I/O. `--resolve-dir` is the project's source root: neither the
    // preload nor the compile reads a relative import that resolves outside
    // it (the input's own directory when the flag is absent).
    let resolve_path_opt = resolve_dir_opt.map(std::path::Path::new);
    // `--component-library` overrides the app config's
    // `compiler.component_libraries`.
    let input = std::path::Path::new(input_path);
    let component_libraries = component_libraries.unwrap_or_else(|| {
        aether_compiler::component_libraries_from_app_config(resolve_path_opt.unwrap_or(input))
    });
    let mut vfs_files =
        aether_compiler::preload_component_libraries(&component_libraries, input, resolve_path_opt);
    vfs_files.extend(aether_compiler::preload_dependencies(input, resolve_path_opt)?);
    let resolver = aether_compiler::MemoryFileResolver::new(vfs_files);

    // Resolve caller-provided initial state. `--state` names a file the
    // caller means to be applied, so not being able to is an error; `--mock`
    // is an offer, taken when the route has a mock file.
    let mut initial_state: Option<serde_json::Value> = None;
    let mut initial_state_raw = String::new();
    if !state_path.is_empty() {
        let content = std::fs::read_to_string(state_path)
            .map_err(|e| format!("cannot read --state {state_path}: {e}"))?;
        initial_state = Some(
            serde_json::from_str::<serde_json::Value>(&content)
                .map_err(|e| format!("--state {state_path} is not JSON: {e}"))?,
        );
        initial_state_raw = content;
    } else if use_mock {
        let in_p = std::path::Path::new(input_path);
        let mock_path = in_p.with_extension("mock.json");
        if mock_path.exists() {
            if let Ok(content) = std::fs::read_to_string(&mock_path) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
                    initial_state = Some(val);
                    initial_state_raw = content;
                }
            }
        }
    }

    let profile =
        aether_compiler::CompilerProfile::from_str_opt(profile_str).unwrap_or_else(|| {
            eprintln!("Unknown --profile value: {profile_str}\n{USAGE}");
            std::process::exit(1)
        });

    let opts = aether_compiler::CompileOptions {
        profile,
        scripting: scripting_enabled,
        trust: aether_compiler::Trust::Trusted,
        resolve_dir: resolve_path_opt,
        initial_state: initial_state.as_ref(),
        component_libraries: &component_libraries,
    };
    let mut sink = aether_compiler::DiagnosticSink::new();
    let start = std::time::Instant::now();
    let pb_res = aether_compiler::compile(
        aether_compiler::Source::File { path: std::path::Path::new(input_path) },
        &resolver,
        &opts,
        &mut sink,
    );
    let duration = start.elapsed();
    let compile_latency_us = duration.as_micros() as u64;
    println!("[AetherCompilerCLI] Compile latency: {} us", compile_latency_us);

    // Most severe first, so the finding that decided the outcome leads.
    if !sink.is_empty() {
        eprintln!("{}", sink.to_text());
    }

    match pb_res {
        Ok(pb_bytes) => {
            if !output_path.is_empty() {
                let mut file = File::create(output_path)?;
                file.write_all(&pb_bytes)?;
                println!(
                    "[AetherCompilerCLI] Successfully compiled TSX to Protobuf {}",
                    output_path
                );
            }
            if !render_png_path.is_empty() {
                let mut render_opts = aether_render_lib::RenderOptions::default();
                if !viewport_str.is_empty() {
                    let (w, h) = aether_render_lib::parse_viewport_arg(viewport_str)
                        .unwrap_or_else(|msg| {
                            eprintln!("{msg}\n{USAGE}");
                            std::process::exit(1)
                        });
                    render_opts.width_dp = w;
                    render_opts.height_dp = h;
                }
                if !density_str.is_empty() {
                    render_opts.density = density_str.parse::<f32>().unwrap_or_else(|_| {
                        eprintln!("Invalid --density value: {density_str}\n{USAGE}");
                        std::process::exit(1)
                    });
                }
                render_opts.dark = is_dark_mode;
                render_opts.is_rtl = is_rtl;
                render_opts.assets_dir = assets_dirs.into_iter().next().or_else(|| {
                    std::path::Path::new(input_path)
                        .parent()
                        .filter(|p| !p.as_os_str().is_empty())
                        .map(std::path::Path::to_path_buf)
                });
                if !initial_state_raw.is_empty() {
                    render_opts.initial_state_json = Some(initial_state_raw);
                }
                let render_start = std::time::Instant::now();
                let session =
                    aether_render_lib::RenderSession::from_pb_bytes(&pb_bytes, render_opts)
                        .map_err(|e| format!("Headless render init failed: {e}"))?;
                session
                    .render_to_file(std::path::Path::new(render_png_path))
                    .map_err(|e| format!("Headless PNG render failed: {e}"))?;
                let render_us = render_start.elapsed().as_micros() as u64;
                println!(
                    "[AetherCompilerCLI] Rendered PNG {} in {} us",
                    render_png_path, render_us
                );
            }
        }
        Err(e) => {
            eprintln!("[AetherCompilerCLI Error] TSX Compilation failed: {}", e);
            std::process::exit(1);
        }
    }

    Ok(())
}

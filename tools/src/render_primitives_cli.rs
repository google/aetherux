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

//! Renders compiled screens headlessly and writes what each one draws as JSON.
//!
//! ```text
//! aether_render_primitives [--css <app.css>]... [--tokens <tokens.pb>] [--viewport WxH] \
//!     <screen.pb>=<out.json>...
//! ```
//!
//! The screens are linked with the app stylesheet and resolved against the design tokens the
//! way the bundler does, so a class and the inline style it stands for draw the same. The
//! output is [`aether_render_lib::scene_primitives_json`]: the input of the cross-dialect
//! rendered-parity check in `compilers/tests/ui_parity.py`.

use std::path::Path;
use std::process::ExitCode;

use aether_render_lib::{
    configure_headless_style_context, parse_viewport_arg, RenderOptions, RenderSession,
};
use aether_web_ssr::css::build_global_style_bundle;
use aether_web_ssr::{AtomicStyleRegistry, CompilerProfile};
use protobuf::AsView as _;

struct Args {
    css: Vec<String>,
    tokens: Option<String>,
    viewport: (f32, f32),
    jobs: Vec<(String, String)>,
}

fn parse_args() -> Result<Args, String> {
    let mut args =
        Args { css: Vec::new(), tokens: None, viewport: (390.0, 844.0), jobs: Vec::new() };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = |flag: &str| it.next().ok_or_else(|| format!("{flag} needs a value"));
        match arg.as_str() {
            "--css" => args.css.push(value("--css")?),
            "--tokens" => args.tokens = Some(value("--tokens")?),
            "--viewport" => args.viewport = parse_viewport_arg(&value("--viewport")?)?,
            flag if flag.starts_with("--") => return Err(format!("unknown flag {flag}")),
            _ => {
                let (input, output) = arg
                    .split_once('=')
                    .ok_or_else(|| format!("expected <screen.pb>=<out.json>, got {arg}"))?;
                args.jobs.push((input.to_string(), output.to_string()));
            }
        }
    }
    if args.jobs.is_empty() {
        return Err("usage: aether_render_primitives [--css <file>]... [--tokens <tokens.pb>] \
                    [--viewport WxH] <screen.pb>=<out.json>..."
            .to_string());
    }
    Ok(args)
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    let tokens = match &args.tokens {
        Some(p) => Some(std::fs::read(p).map_err(|e| format!("{p}: {e}"))?),
        None => None,
    };
    let stylesheet = if args.css.is_empty() {
        None
    } else {
        // The bundler only reads absolute paths when no app directory is given.
        let css = args
            .css
            .iter()
            .map(|p| std::fs::canonicalize(p).map(|p| p.display().to_string()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("--css: {e}"))?;
        Some(
            build_global_style_bundle(
                &css,
                None,
                None,
                &AtomicStyleRegistry::default(),
                CompilerProfile::Parity,
            )
            .proto_stylesheet,
        )
    };
    configure_headless_style_context(stylesheet.as_ref().map(|s| s.as_view()), tokens.as_deref());

    for (input, output) in &args.jobs {
        let bytes = std::fs::read(input).map_err(|e| format!("{input}: {e}"))?;
        let options = RenderOptions {
            width_dp: args.viewport.0,
            height_dp: args.viewport.1,
            ..RenderOptions::default()
        };
        let session =
            RenderSession::from_pb_bytes(&bytes, options).map_err(|e| format!("{input}: {e}"))?;
        let prims = session.scene_primitives().map_err(|e| format!("{input}: {e}"))?;
        if let Some(dir) = Path::new(output).parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let text = serde_json::to_string_pretty(&prims).map_err(|e| e.to_string())?;
        std::fs::write(output, text).map_err(|e| format!("{output}: {e}"))?;
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("aether_render_primitives: {e}");
            ExitCode::FAILURE
        }
    }
}

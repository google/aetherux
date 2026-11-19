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

//! Links compiled screens the way the bundler does, for the client tests that mount them.
//!
//! The route goldens are compiler output: inline styles plus `class_selectors`. The client styles
//! nodes only through a linked `StyleTable`, so the tests mount these linked twins instead, after
//! loading the one table they all link into.
//!
//! ```text
//! link_route_goldens --css <app.css> --strip_prefix <dir/> --out_dir <dir> <screen.pb>...
//! ```
//!
//! Writes `<out_dir>/<screen path without strip_prefix>` for each screen (just its file name when
//! the path does not start with the prefix), on the native wire and naming the table by hash, and
//! `<out_dir>/style_table.pb`. Linker findings are printed; they do not fail
//! the build (the route goldens are not required to be finding-free).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use aether_styles::{InlineLinker, RuleIndex};
use aether_web_ssr::css::build_global_style_bundle;
use aether_web_ssr::{AtomicStyleRegistry, CompilerProfile};
use protobuf::AsView as _;

struct Args {
    css: Vec<String>,
    strip_prefix: String,
    out_dir: PathBuf,
    screens: Vec<String>,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        css: Vec::new(),
        strip_prefix: String::new(),
        out_dir: PathBuf::new(),
        screens: Vec::new(),
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = |flag: &str| it.next().ok_or_else(|| format!("{flag} needs a value"));
        match arg.as_str() {
            "--css" => args.css.push(value("--css")?),
            "--strip_prefix" => args.strip_prefix = value("--strip_prefix")?,
            "--out_dir" => args.out_dir = PathBuf::from(value("--out_dir")?),
            flag if flag.starts_with("--") => return Err(format!("unknown flag {flag}")),
            _ => args.screens.push(arg),
        }
    }
    if args.out_dir.as_os_str().is_empty() || args.screens.is_empty() {
        return Err("usage: link_route_goldens [--css <file>]... [--strip_prefix <dir/>] \
                    --out_dir <dir> <screen.pb>..."
            .to_string());
    }
    Ok(args)
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    let mut rules = RuleIndex::new();
    if !args.css.is_empty() {
        // The bundler only reads absolute paths when no app directory is given. Not
        // canonicalized: a sandboxed input may be a symlink into a content store, away from the
        // `theme.css` beside it.
        let css = args
            .css
            .iter()
            .map(|p| std::path::absolute(p).map(|p| p.display().to_string()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("--css: {e}"))?;
        let bundle = build_global_style_bundle(
            &css,
            None,
            None,
            &AtomicStyleRegistry::default(),
            CompilerProfile::Parity,
        );
        rules.add_sheet(bundle.proto_stylesheet.as_view(), "app");
    }
    let mut linker = InlineLinker::with_rules(rules);
    for screen in &args.screens {
        let bytes = std::fs::read(screen).map_err(|e| format!("{screen}: {e}"))?;
        let (linked, findings) =
            linker.link(&bytes).ok_or_else(|| format!("{screen}: not a UIScreen"))?;
        for f in findings {
            eprintln!("{screen}: {} #{}: {}", f.code, f.node_id, f.message);
        }
        let rel = match screen.strip_prefix(&args.strip_prefix) {
            Some(rel) if !args.strip_prefix.is_empty() => PathBuf::from(rel),
            _ => PathBuf::from(Path::new(screen).file_name().unwrap_or_default()),
        };
        write(&args.out_dir.join(rel), &linked)?;
    }
    write(&args.out_dir.join("style_table.pb"), &linker.table_bytes())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("link_route_goldens: {e}");
            ExitCode::FAILURE
        }
    }
}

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

//! `aether fix`: applies the machine-applicable edits the compiler's findings
//! carry, and recompiles, so a component that failed for a mechanical reason
//! compiles without another authoring turn.
//!
//! The edits are the compiler's (`aether_compiler::fix`): JSX text the parser
//! cannot read kept as text (`x < 5`, `a -> b`, TeX braces), TeX math that
//! parses but renders wrong (AE1101), the import of a component the file uses
//! but never imported, and `attr="default"` left out. Each is applied only
//! when it cannot change what the author meant; a round that would make the
//! compile worse is not kept. Writes the result back (keeping a `.bak`)
//! unless `--dry-run`.

use std::path::{Path, PathBuf};

use aether_compiler::{
    component_libraries_from_app_config, fix_source, preload_component_libraries,
    preload_dependencies, AetherDiagnostic, CompileOptions, CompilerProfile, FixOptions,
    FixOutcome, MemoryFileResolver, Trust,
};
use serde_json::{json, Value};

const USAGE: &str = "\
Usage: aether_fix --input Component.tsx [--resolve-dir DIR] [--profile parity|strict|permissive]
                  [--scripting enabled|disabled] [--component-library SPEC ...]
                  [--max-rounds 8] [--dry-run] [--json]

Applies the edits the compiler's findings carry (AE1001 JSX-text escapes,
AE1101 TeX math in JSX text, AE1047 missing component imports, AE1066
`attr=\"default\"`, built-ins imported from a module), recompiling after each
round, and writes the result back
(original kept as <file>.bak) unless --dry-run. Exits 0 when the file compiles
afterwards, 2 when it still does not, 1 on a usage or I/O error.";

#[derive(Debug)]
struct Args {
    input: PathBuf,
    resolve_dir: Option<PathBuf>,
    profile: CompilerProfile,
    scripting: bool,
    max_rounds: usize,
    /// `--component-library`, repeatable: overrides the app config's
    /// `compiler.component_libraries` when given.
    component_libraries: Option<Vec<String>>,
    dry_run: bool,
    json: bool,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut a = Args {
        input: PathBuf::new(),
        resolve_dir: None,
        profile: CompilerProfile::Parity,
        scripting: true,
        max_rounds: FixOptions::default().max_rounds,
        component_libraries: None,
        dry_run: false,
        json: false,
    };
    let mut i = 1;
    let value = |i: usize| -> Result<&str, String> {
        args.get(i + 1).map(String::as_str).ok_or_else(|| format!("{} needs a value", args[i]))
    };
    while i < args.len() {
        match args[i].as_str() {
            "--input" => {
                a.input = PathBuf::from(value(i)?);
                i += 1;
            }
            "--resolve-dir" => {
                a.resolve_dir = Some(PathBuf::from(value(i)?));
                i += 1;
            }
            "--profile" => {
                let v = value(i)?;
                a.profile = CompilerProfile::from_str_opt(v)
                    .ok_or_else(|| format!("unknown --profile value: {v}"))?;
                i += 1;
            }
            "--scripting" => {
                a.scripting = match value(i)? {
                    "enabled" | "true" => true,
                    "disabled" | "false" => false,
                    other => return Err(format!("unknown --scripting value: {other}")),
                };
                i += 1;
            }
            "--max-rounds" => {
                let v = value(i)?;
                a.max_rounds =
                    v.parse().map_err(|_| format!("--max-rounds takes a whole number, not {v}"))?;
                i += 1;
            }
            "--component-library" => {
                a.component_libraries.get_or_insert_with(Vec::new).push(value(i)?.to_owned());
                i += 1;
            }
            "--dry-run" => a.dry_run = true,
            "--json" => a.json = true,
            "--help" | "-h" => return Err(String::new()),
            other if a.input.as_os_str().is_empty() && !other.starts_with('-') => {
                a.input = PathBuf::from(other);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
        i += 1;
    }
    if a.input.as_os_str().is_empty() {
        return Err("--input is required".to_owned());
    }
    Ok(a)
}

/// Whether `aether fix` edits sources of `path`'s dialect: the JSX compiler's.
fn is_supported(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("tsx" | "jsx" | "ts" | "js")
    )
}

fn diagnostic_json(d: &AetherDiagnostic) -> Value {
    json!({
        "code": d.code,
        "severity": d.severity.as_str(),
        "line": d.span.line,
        "column": d.span.column,
        "message": d.message,
        "suggested_fix": d.suggested_fix,
        "fixable": d.replacement.is_some(),
    })
}

/// The `--json` report.
fn report_json(input: &Path, outcome: Option<&FixOutcome>, written: bool) -> Value {
    let Some(o) = outcome else {
        return json!({
            "input": input.display().to_string(),
            "supported": false,
            "applied": [],
            "remaining": [],
            "written": false,
        });
    };
    let remaining: Vec<Value> = o
        .diagnostics
        .iter()
        .filter(|d| d.severity >= aether_compiler::DiagnosticSeverity::Warning)
        .map(diagnostic_json)
        .collect();
    json!({
        "input": input.display().to_string(),
        "supported": true,
        "compiled_before": o.compiled_before,
        "compiled": o.compiled,
        "rounds": o.rounds,
        "applied": o.applied,
        "remaining": remaining,
        "written": written,
    })
}

fn run(args: &Args) -> Result<bool, String> {
    if !is_supported(&args.input) {
        if args.json {
            println!("{}", report_json(&args.input, None, false));
        } else {
            eprintln!(
                "aether fix applies compiler fixes to .tsx/.jsx sources; {} is not supported yet.",
                args.input.display()
            );
        }
        return Ok(true);
    }
    let source = std::fs::read_to_string(&args.input)
        .map_err(|e| format!("cannot read {}: {e}", args.input.display()))?;
    let libraries = args.component_libraries.clone().unwrap_or_else(|| {
        component_libraries_from_app_config(args.resolve_dir.as_deref().unwrap_or(&args.input))
    });
    let mut files =
        preload_component_libraries(&libraries, &args.input, args.resolve_dir.as_deref());
    files.extend(
        preload_dependencies(&args.input, args.resolve_dir.as_deref())
            .map_err(|e| format!("cannot read the imports of {}: {e}", args.input.display()))?,
    );
    let resolver = MemoryFileResolver::new(files);
    let opts = CompileOptions {
        profile: args.profile,
        scripting: args.scripting,
        trust: Trust::Trusted,
        resolve_dir: args.resolve_dir.as_deref(),
        initial_state: None,
        component_libraries: &libraries,
    };
    let outcome = fix_source(
        &args.input,
        &source,
        &resolver,
        &opts,
        &FixOptions { max_rounds: args.max_rounds },
    );
    let changed = outcome.source != source;
    let written = changed && !args.dry_run;
    if written {
        let backup = PathBuf::from(format!("{}.bak", args.input.display()));
        std::fs::write(&backup, &source)
            .map_err(|e| format!("cannot write {}: {e}", backup.display()))?;
        std::fs::write(&args.input, &outcome.source)
            .map_err(|e| format!("cannot write {}: {e}", args.input.display()))?;
    }
    if args.json {
        println!("{}", report_json(&args.input, Some(&outcome), written));
    } else {
        let name = args.input.display();
        for a in &outcome.applied {
            println!("{name}:{}:{} {} `{}` -> `{}`", a.line, a.column, a.code, a.before, a.after);
        }
        let verdict = match (outcome.compiled_before, outcome.compiled) {
            (_, true) if outcome.applied.is_empty() => "compiles; nothing to fix".to_owned(),
            (false, true) => "now compiles".to_owned(),
            (true, true) => "still compiles".to_owned(),
            (_, false) => {
                let left = outcome
                    .diagnostics
                    .iter()
                    .filter(|d| d.severity >= aether_compiler::DiagnosticSeverity::Error)
                    .count();
                format!("still fails with {left} error(s) that need an author")
            }
        };
        let action = if written {
            format!("; wrote {name} (original in {name}.bak)")
        } else if changed {
            " (dry run; nothing written)".to_owned()
        } else {
            String::new()
        };
        println!(
            "aether fix: {} edit(s) in {} round(s); {verdict}{action}",
            outcome.applied.len(),
            outcome.rounds
        );
    }
    Ok(outcome.compiled)
}

fn main() {
    let argv: Vec<String> = std::env::args().collect();
    let args = match parse_args(&argv) {
        Ok(a) => a,
        Err(msg) => {
            if msg.is_empty() {
                println!("{USAGE}");
                std::process::exit(0);
            }
            eprintln!("{msg}\n{USAGE}");
            std::process::exit(1);
        }
    };
    match run(&args) {
        Ok(true) => {}
        Ok(false) => std::process::exit(2),
        Err(msg) => {
            eprintln!("aether fix: {msg}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(s: &[&str]) -> Vec<String> {
        std::iter::once("aether_fix").chain(s.iter().copied()).map(String::from).collect()
    }

    #[test]
    fn parses_flags_and_a_positional_input() {
        let a = parse_args(&argv(&["App.tsx", "--max-rounds", "3", "--dry-run", "--json"]))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(a.input, PathBuf::from("App.tsx"));
        assert_eq!(a.max_rounds, 3);
        assert!(a.dry_run && a.json && a.scripting);
        let b = parse_args(&argv(&["--input", "x.tsx", "--profile", "strict", "--scripting", "off"]));
        assert!(b.is_err());
        assert!(parse_args(&argv(&["--dry-run"])).is_err());
    }

    #[test]
    fn only_jsx_dialects_are_supported() {
        assert!(is_supported(Path::new("a/App.tsx")));
        assert!(is_supported(Path::new("a/App.jsx")));
        assert!(!is_supported(Path::new("a/App.kt")));
        assert!(!is_supported(Path::new("a/app.dart")));
    }

    #[test]
    fn fixes_a_file_on_disk_and_keeps_a_backup() {
        let dir = std::env::temp_dir().join(format!("aether_fix_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
        let input = dir.join("App.tsx");
        let before = "export default function App() {\n  return <Text id=\"t\">x < 5</Text>;\n}\n";
        std::fs::write(&input, before).unwrap_or_else(|e| panic!("{e}"));
        let args = parse_args(&argv(&["--input", &input.display().to_string(), "--resolve-dir", &dir.display().to_string()]))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(run(&args), Ok(true));
        let after = std::fs::read_to_string(&input).unwrap_or_default();
        assert!(after.contains(r#"x {"<"} 5"#), "{after}");
        let backup = std::fs::read_to_string(dir.join("App.tsx.bak")).unwrap_or_default();
        assert_eq!(backup, before);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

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
//!
//! Compose (`.kt`), SwiftUI (`.swift`) and Flutter (`.dart`) sources get the
//! fixes in [`dialects`]: an icon name the renderers do not draw everywhere
//! becomes its catalog variant (AE1093), and an unused platform import is
//! removed (Compose AE2002).

use std::path::{Path, PathBuf};

use aether_compiler::{
    component_libraries_from_app_config, fix_source, preload_component_libraries,
    preload_dependencies, AetherDiagnostic, CompileOptions, CompilerProfile, FixOptions,
    FixOutcome, MemoryFileResolver, Trust,
};
use aether_fix::{dialects, standalone};
use serde_json::{json, Value};

const USAGE: &str = "\
Usage: aether_fix --input Component.tsx [--resolve-dir DIR] [--profile parity|strict|permissive]
                  [--scripting enabled|disabled] [--component-library SPEC ...]
                  [--max-rounds 8] [--standalone] [--dry-run] [--json]

Applies the edits the compiler's findings carry (AE1001 JSX-text escapes,
AE1101 TeX math in JSX text, AE1047 missing component imports, AE1066
`attr=\"default\"`, built-ins imported from a module) to .tsx/.jsx, and to
.kt/.swift/.dart the icon catalog variant (AE1093) and unused platform imports
(Compose AE2002), recompiling after each round, and writes the result back
(original kept as <file>.bak) unless --dry-run. Exits 0 when the file compiles
afterwards, 2 when it still does not, 1 on a usage or I/O error.

--standalone checks the file against its own platform with no Aether runtime:
any SF Symbol or Material icon is valid there, so AE1093 is neither fixed nor
reported, and each Aether-only construct (`@Screen`, Aether imports, `<VStack>`
without an import, ...) is reported as AE2119 (and exits 2).";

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
    /// `--standalone`: check the file as a stock platform source (no Aether runtime).
    standalone: bool,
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
        standalone: false,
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
            "--standalone" => a.standalone = true,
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

/// Whether `aether fix` edits sources of `path`'s dialect with the JSX compiler's edits.
fn is_supported(path: &Path) -> bool {
    matches!(path.extension().and_then(|e| e.to_str()), Some("tsx" | "jsx" | "ts" | "js"))
}

/// `aether fix` for a Compose, SwiftUI or Flutter source.
fn run_dialect(args: &Args, dialect: dialects::Dialect) -> Result<bool, String> {
    let source = std::fs::read_to_string(&args.input)
        .map_err(|e| format!("cannot read {}: {e}", args.input.display()))?;
    let profile = match args.profile {
        CompilerProfile::Strict => "strict",
        CompilerProfile::Permissive => "permissive",
        CompilerProfile::Parity => "parity",
    };
    let outcome = dialects::fix_with_options(
        dialect,
        &source,
        &args.input,
        args.resolve_dir.as_deref(),
        profile,
        args.max_rounds,
        args.standalone,
    );
    let purity = standalone_findings(args, &outcome.source);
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
        let applied: Vec<Value> = outcome
            .applied
            .iter()
            .map(|a| {
                json!({"code": a.code, "line": a.line, "column": a.column, "before": a.before, "after": a.after})
            })
            .collect();
        let remaining: Vec<Value> = outcome
            .findings
            .iter()
            .filter(|f| f.warning_or_worse)
            .map(|f| {
                json!({
                    "code": f.code,
                    "severity": if f.is_error { "error" } else { "warning" },
                    "line": f.line,
                    "column": f.column,
                    "message": f.message,
                    "suggested_fix": f.suggestion,
                    "fixable": false,
                })
            })
            .chain(purity.iter().map(standalone_json))
            .collect();
        println!(
            "{}",
            json!({
                "input": args.input.display().to_string(),
                "supported": true,
                "compiled_before": outcome.compiled_before,
                "compiled": outcome.compiled,
                "rounds": outcome.rounds,
                "applied": applied,
                "remaining": remaining,
                "written": written,
                "standalone": args.standalone,
            })
        );
    } else {
        let name = args.input.display();
        for a in &outcome.applied {
            println!("{name}:{}:{} {} `{}` -> `{}`", a.line, a.column, a.code, a.before, a.after);
        }
        print_standalone_findings(&name.to_string(), &purity);
        println!(
            "aether fix: {} edit(s) in {} round(s); {}{}",
            outcome.applied.len(),
            outcome.rounds,
            if outcome.compiled { "compiles" } else { "still fails to compile" },
            if written {
                format!("; wrote {name} (original in {name}.bak)")
            } else {
                String::new()
            }
        );
    }
    Ok(outcome.compiled && purity.is_empty())
}

/// The `--standalone` purity findings for `source` (empty without `--standalone`).
fn standalone_findings(args: &Args, source: &str) -> Vec<standalone::StandaloneViolation> {
    let dialect = args
        .input
        .extension()
        .and_then(|e| e.to_str())
        .and_then(standalone::StandaloneDialect::from_hint);
    match dialect {
        Some(d) if args.standalone => standalone::standalone_violations(d, source),
        _ => Vec::new(),
    }
}

fn standalone_json(v: &standalone::StandaloneViolation) -> Value {
    json!({
        "code": standalone::STANDALONE_CODE,
        "severity": "error",
        "line": v.line,
        "column": v.column,
        "message": v.message,
        "suggested_fix": v.suggestion,
        "fixable": false,
    })
}

fn print_standalone_findings(name: &str, purity: &[standalone::StandaloneViolation]) {
    for v in purity {
        println!(
            "{name}:{}:{} {} {} Fix: {}",
            v.line,
            v.column,
            standalone::STANDALONE_CODE,
            v.message,
            v.suggestion
        );
    }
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
fn report_json(
    input: &Path,
    outcome: Option<&FixOutcome>,
    written: bool,
    standalone_mode: bool,
    purity: &[standalone::StandaloneViolation],
) -> Value {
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
        .filter(|d| !(standalone_mode && standalone::standalone_suppresses(d.code.as_str())))
        .map(diagnostic_json)
        .chain(purity.iter().map(standalone_json))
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
        "standalone": standalone_mode,
    })
}

fn run(args: &Args) -> Result<bool, String> {
    if let Some(dialect) = dialects::Dialect::of(&args.input) {
        return run_dialect(args, dialect);
    }
    if !is_supported(&args.input) {
        if args.json {
            println!("{}", report_json(&args.input, None, false, args.standalone, &[]));
        } else {
            eprintln!(
                "aether fix applies compiler fixes to .tsx/.jsx/.kt/.swift/.dart sources; {} is not supported.",
                args.input.display()
            );
        }
        return Ok(true);
    }
    let source = std::fs::read_to_string(&args.input)
        .map_err(|e| format!("cannot read {}: {e}", args.input.display()))?;
    let default_resolve_dir = args.resolve_dir.clone().or_else(|| {
        let parent = args.input.parent().filter(|p| !p.as_os_str().is_empty() && p.exists())?;
        if let Some(gp) = parent.parent().filter(|p| !p.as_os_str().is_empty() && p.exists()) {
            if gp.join("styles/global.css").is_file() {
                return Some(gp.to_path_buf());
            }
        }
        Some(parent.to_path_buf())
    });
    let resolve_dir = default_resolve_dir.as_deref();
    let libraries = args
        .component_libraries
        .clone()
        .unwrap_or_else(|| component_libraries_from_app_config(resolve_dir.unwrap_or(&args.input)));
    let mut files = preload_component_libraries(&libraries, &args.input, resolve_dir);
    files.extend(
        preload_dependencies(&args.input, resolve_dir)
            .map_err(|e| format!("cannot read the imports of {}: {e}", args.input.display()))?,
    );
    let resolver = MemoryFileResolver::new(files);
    let initial_state: Option<Value> =
        std::fs::read_to_string(args.input.with_extension("mock.json"))
            .ok()
            .filter(|s| !s.trim().is_empty())
            .and_then(|s| serde_json::from_str(&s).ok());
    let opts = CompileOptions {
        profile: args.profile,
        scripting: args.scripting,
        trust: Trust::Trusted,
        resolve_dir,
        initial_state: initial_state.as_ref(),
        component_libraries: &libraries,
    };
    let outcome = fix_source(
        &args.input,
        &source,
        &resolver,
        &opts,
        &FixOptions { max_rounds: args.max_rounds },
    );
    let purity = standalone_findings(args, &outcome.source);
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
        println!("{}", report_json(&args.input, Some(&outcome), written, args.standalone, &purity));
    } else {
        let name = args.input.display();
        for a in &outcome.applied {
            println!("{name}:{}:{} {} `{}` -> `{}`", a.line, a.column, a.code, a.before, a.after);
        }
        print_standalone_findings(&name.to_string(), &purity);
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
    Ok(outcome.compiled && purity.is_empty())
}

fn main() {
    main_with_args(std::env::args().collect());
}

/// The CLI with `argv` (`argv[0]` is the program name): also `aether_render fix ...`.
pub(crate) fn main_with_args(argv: Vec<String>) {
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
        let b =
            parse_args(&argv(&["--input", "x.tsx", "--profile", "strict", "--scripting", "off"]));
        assert!(b.is_err());
        assert!(parse_args(&argv(&["--dry-run"])).is_err());
    }

    #[test]
    fn every_dialect_is_supported() {
        assert!(is_supported(Path::new("a/App.tsx")));
        assert!(is_supported(Path::new("a/App.jsx")));
        assert_eq!(dialects::Dialect::of(Path::new("a/App.kt")), Some(dialects::Dialect::Compose));
        assert_eq!(dialects::Dialect::of(Path::new("a/App.swift")), Some(dialects::Dialect::Swift));
        assert_eq!(dialects::Dialect::of(Path::new("a/app.dart")), Some(dialects::Dialect::Dart));
        assert_eq!(dialects::Dialect::of(Path::new("a/app.css")), None);
    }

    #[test]
    fn fixes_a_file_on_disk_and_keeps_a_backup() {
        let dir = std::env::temp_dir().join(format!("aether_fix_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
        let input = dir.join("App.tsx");
        let before = "export default function App() {\n  return <Text id=\"t\">x < 5</Text>;\n}\n";
        std::fs::write(&input, before).unwrap_or_else(|e| panic!("{e}"));
        let args = parse_args(&argv(&[
            "--input",
            &input.display().to_string(),
            "--resolve-dir",
            &dir.display().to_string(),
        ]))
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(run(&args), Ok(true));
        let after = std::fs::read_to_string(&input).unwrap_or_default();
        assert!(after.contains(r#"x {"<"} 5"#), "{after}");
        let backup = std::fs::read_to_string(dir.join("App.tsx.bak")).unwrap_or_default();
        assert_eq!(backup, before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn standalone_reports_aether_only_constructs_and_fails() {
        let dir =
            std::env::temp_dir().join(format!("aether_fix_standalone_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
        let input = dir.join("App.tsx");
        std::fs::write(
            &input,
            "export default function App() {\n  return <VStack><Text>Hi</Text></VStack>;\n}\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let path = input.display().to_string();
        let plain =
            parse_args(&argv(&["--input", &path, "--dry-run"])).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(run(&plain), Ok(true));
        let strict = parse_args(&argv(&["--input", &path, "--dry-run", "--standalone"]))
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(strict.standalone);
        assert_eq!(
            standalone_findings(&strict, &std::fs::read_to_string(&input).unwrap_or_default())
                .len(),
            2
        );
        assert_eq!(run(&strict), Ok(false));
        let stock = dir.join("Stock.tsx");
        std::fs::write(
            &stock,
            "export default function Stock() {\n  return <div><span>Hi</span></div>;\n}\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let stock_args = parse_args(&argv(&[
            "--input",
            &stock.display().to_string(),
            "--dry-run",
            "--standalone",
        ]))
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(run(&stock_args), Ok(true));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

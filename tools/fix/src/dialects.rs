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

//! `aether fix` for the Compose (`.kt`), SwiftUI (`.swift`) and Flutter (`.dart`) dialects.
//!
//! These compilers' findings carry no edits, so the fixes are written here, from a finding's
//! code and source span. Each fix keeps what the author meant:
//!
//! - `AE1093` (an icon name the renderers do not draw on every platform): the catalog name the
//!   author's reaches by dropping only frame and fill variants
//!   ([`aether_common::icons::catalog_variant`]): `arrow.up.circle.fill` is `arrow.up`,
//!   `Icons.Filled.DeleteOutlined` is `Icons.Filled.Delete`.
//! - Compose `AE2002` on an import of a platform API (`import android.graphics.Paint`) the file
//!   never uses: the import is removed.
//!
//! A round is kept only when the recompile is no worse: it compiles if the original did, has
//! no more errors, and has fewer findings of the fixed codes.

use std::path::Path;

use aether_compose_compiler::diag::{ComposeCompilerProfile, ComposeDiagnosticSink};
use aether_compose_compiler::{compile_compose_str_with_spans, ComposeCompileOptions};
use aether_flutter_compiler::diag::{DartCompilerProfile, DartDiagnosticSink};
use aether_flutter_compiler::{compile_dart_str_with_spans, DartCompileOptions};
use aether_swift_compiler::diag::{SwiftCompilerProfile, SwiftDiagnosticSink};
use aether_swift_compiler::{compile_swift_str_with_spans, SwiftCompileOptions};

/// A source dialect `aether fix` edits besides JSX.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    Compose,
    Swift,
    Dart,
}

impl Dialect {
    pub fn of(path: &Path) -> Option<Self> {
        Self::from_hint(path.extension().and_then(|e| e.to_str())?)
    }

    pub fn from_hint(hint: &str) -> Option<Self> {
        match hint.trim().trim_start_matches('.').to_ascii_lowercase().as_str() {
            "kt" | "kts" | "compose" | "kotlin" => Some(Self::Compose),
            "swift" | "swiftui" => Some(Self::Swift),
            "dart" | "flutter" => Some(Self::Dart),
            _ => None,
        }
    }

    pub fn default_extension(self) -> &'static str {
        match self {
            Self::Compose => "kt",
            Self::Swift => "swift",
            Self::Dart => "dart",
        }
    }
}

/// The codes this module fixes.
pub const FIXED_CODES: [&str; 2] = ["AE1093", "AE2002"];

/// One compiler finding, as every dialect reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub code: String,
    pub is_error: bool,
    pub warning_or_worse: bool,
    pub message: String,
    pub suggestion: Option<String>,
    pub line: usize,
    pub column: usize,
    pub offset: usize,
    pub len: usize,
}

/// One edit `fix` applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    pub code: String,
    pub line: usize,
    pub column: usize,
    pub before: String,
    pub after: String,
}

/// What `fix` did to a source.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub source: String,
    pub compiled_before: bool,
    pub compiled: bool,
    pub rounds: usize,
    pub applied: Vec<Applied>,
    pub findings: Vec<Finding>,
}

/// Compiles `src` as `dialect`, returning whether it compiled and its findings.
pub fn compile(dialect: Dialect, src: &str, path: &Path, profile: &str) -> (bool, Vec<Finding>) {
    compile_with_resolve_dir(dialect, src, path, None, profile)
}

/// Compiles `src` as `dialect` with an optional explicit `resolve_dir` override.
pub fn compile_with_resolve_dir(
    dialect: Dialect,
    src: &str,
    path: &Path,
    explicit_resolve_dir: Option<&Path>,
    profile: &str,
) -> (bool, Vec<Finding>) {
    macro_rules! collect {
        ($sink:expr) => {
            $sink
                .diagnostics()
                .iter()
                .map(|d| Finding {
                    code: d.code.to_string(),
                    is_error: matches!(d.severity, S::Error | S::Fatal),
                    warning_or_worse: !matches!(d.severity, S::Suggestion),
                    message: d.message.clone(),
                    suggestion: d.suggestion.clone(),
                    line: d.span.line,
                    column: d.span.col,
                    offset: d.span.offset,
                    len: d.span.len,
                })
                .collect::<Vec<_>>()
        };
    }
    let resolve_dir = explicit_resolve_dir.map(Path::to_path_buf).or_else(|| {
        path.parent().filter(|p| !p.as_os_str().is_empty()).and_then(|parent| {
            if let Some(gp) = parent.parent() {
                if gp.join("styles/global.css").is_file() {
                    return Some(gp.to_path_buf());
                }
            }
            Some(parent.to_path_buf())
        })
    });
    let initial_state: Option<serde_json::Value> =
        std::fs::read_to_string(path.with_extension("mock.json"))
            .ok()
            .filter(|s| !s.trim().is_empty())
            .and_then(|s| serde_json::from_str(&s).ok());
    match dialect {
        Dialect::Swift => {
            let opts = SwiftCompileOptions {
                profile: match profile {
                    "strict" => SwiftCompilerProfile::Strict,
                    "permissive" => SwiftCompilerProfile::Permissive,
                    _ => SwiftCompilerProfile::Parity,
                },
                resolve_dir,
                initial_state,
                ..Default::default()
            };
            let mut sink = SwiftDiagnosticSink::new();
            let ok = compile_swift_str_with_spans(src, path, &opts, &mut sink).is_ok();
            use aether_swift_compiler::diag::Severity as S;
            (ok, collect!(sink))
        }
        Dialect::Compose => {
            let opts = ComposeCompileOptions {
                profile: match profile {
                    "strict" => ComposeCompilerProfile::Strict,
                    "permissive" => ComposeCompilerProfile::Permissive,
                    _ => ComposeCompilerProfile::Parity,
                },
                scripting: true,
                resolve_dir,
                initial_state,
                ..Default::default()
            };
            let mut sink = ComposeDiagnosticSink::new();
            let ok = compile_compose_str_with_spans(src, path, &opts, &mut sink).is_ok();
            use aether_compose_compiler::diag::Severity as S;
            (ok, collect!(sink))
        }
        Dialect::Dart => {
            let opts = DartCompileOptions {
                profile: match profile {
                    "strict" => DartCompilerProfile::Strict,
                    "permissive" => DartCompilerProfile::Permissive,
                    _ => DartCompilerProfile::Parity,
                },
                resolve_dir,
                initial_state,
                ..Default::default()
            };
            let mut sink = DartDiagnosticSink::new();
            let ok = compile_dart_str_with_spans(src, path, &opts, &mut sink).is_ok();
            use aether_flutter_compiler::diag::Severity as S;
            (ok, collect!(sink))
        }
    }
}

/// A byte-range replacement in the source.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Edit {
    start: usize,
    end: usize,
    text: String,
    code: String,
    line: usize,
    column: usize,
}

/// `CamelCase` as `snake_case` (`DeleteOutlined` is `delete_outlined`).
fn camel_to_snake(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for (i, c) in s.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// `snake_case` as `CamelCase`.
fn snake_to_camel(s: &str) -> String {
    s.split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default()
        })
        .collect()
}

/// The icon name a finding's message quotes (`Icon \`arrow.up.circle.fill\` is not ...`).
fn quoted_name(message: &str) -> Option<&str> {
    let open = message.find('`')?;
    let rest = &message[open + 1..];
    Some(&rest[..rest.find('`')?])
}

/// The icon reference in `region` (a finding's span) and the catalog name it should be: the
/// string literal holding `name` (`"arrow.up.circle.fill"`), or the last part of an `Icons.`
/// reference (`Icons.Filled.DeleteOutlined`, `Icons.delete_outlined`). `name` is the one the
/// finding quotes, so a span that holds other strings too (`Label("Trips", systemImage: ...)`)
/// edits the right one. Returns the byte range of the name within `region` and its replacement.
fn icon_fix_in(region: &str, name: Option<&str>) -> Option<(usize, usize, String)> {
    let literal = match name {
        Some(n) if !n.starts_with("Icons.") && !n.starts_with("Symbols.") => region
            .find(&format!("\"{n}\""))
            .or_else(|| region.find(&format!("'{n}'")))
            .map(|i| (i + 1, n)),
        Some(_) => None,
        None => region
            .find('"')
            .and_then(|open| {
                let rest = &region[open + 1..];
                rest.find('"').map(|close| (open + 1, &rest[..close]))
            })
            .or_else(|| {
                region.find('\'').and_then(|open| {
                    let rest = &region[open + 1..];
                    rest.find('\'').map(|close| (open + 1, &rest[..close]))
                })
            }),
    };
    if let Some((start, n)) = literal {
        let fixed = aether_common::icons::catalog_variant(n)?;
        return Some((start, start + n.len(), fixed));
    }
    let (at, prefix_len) = region
        .find("Icons.")
        .map(|i| (i, "Icons.".len()))
        .or_else(|| region.find("Symbols.").map(|i| (i, "Symbols.".len())))?;
    let tail = &region[at + prefix_len..];
    let end = tail
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
        .unwrap_or(tail.len());
    let qualified = &tail[..end];
    let last_dot = qualified.rfind('.').map(|i| i + 1).unwrap_or(0);
    let member = &qualified[last_dot..];
    let start = at + prefix_len + last_dot;
    let camel = member.chars().next().is_some_and(|c| c.is_ascii_uppercase());
    let fixed = if camel {
        snake_to_camel(&aether_common::icons::catalog_variant(&camel_to_snake(member))?)
    } else {
        aether_common::icons::catalog_variant(member)?
    };
    (fixed != member).then_some((start, start + member.len(), fixed))
}

/// The line `offset` is on, as a byte range including its line break.
fn line_range(src: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(src.len());
    let start = src[..offset].rfind('\n').map_or(0, |i| i + 1);
    let end = src[offset..].find('\n').map_or(src.len(), |i| offset + i + 1);
    (start, end)
}

/// Byte range of 1-based line `line_no` in `src` when a diagnostic carries line/col without offset.
fn line_number_range(src: &str, line_no: usize) -> Option<(usize, usize)> {
    if line_no == 0 {
        return None;
    }
    let mut cur = 1usize;
    let mut start = 0usize;
    for (idx, b) in src.bytes().enumerate() {
        if cur == line_no {
            let end = src[start..].find('\n').map_or(src.len(), |i| start + i);
            return Some((start, end));
        }
        if b == b'\n' {
            cur += 1;
            start = idx + 1;
        }
    }
    (cur == line_no && start <= src.len()).then_some((start, src.len()))
}

/// Whether `name` appears in `src` as a whole word outside `skip`.
fn used_outside(src: &str, name: &str, skip: (usize, usize)) -> bool {
    let bytes = src.as_bytes();
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut from = 0;
    while let Some(i) = src[from..].find(name) {
        let at = from + i;
        let end = at + name.len();
        let bounded =
            (at == 0 || !is_word(bytes[at - 1])) && (end >= bytes.len() || !is_word(bytes[end]));
        if bounded && !(at >= skip.0 && end <= skip.1) {
            return true;
        }
        from = end;
    }
    false
}

/// The edits for `findings` in `src`.
fn propose(dialect: Dialect, src: &str, findings: &[Finding]) -> Vec<Edit> {
    let mut edits: Vec<Edit> = Vec::new();
    for f in findings {
        let (start, end) = if f.offset == 0 && f.len <= 1 && f.line > 1 {
            line_number_range(src, f.line).unwrap_or((0, 0))
        } else {
            (f.offset.min(src.len()), (f.offset + f.len).min(src.len()))
        };
        match f.code.as_str() {
            "AE1093" if end > start && src.is_char_boundary(start) && src.is_char_boundary(end) => {
                if let Some((s, e, text)) = icon_fix_in(&src[start..end], quoted_name(&f.message)) {
                    edits.push(Edit {
                        start: start + s,
                        end: start + e,
                        text,
                        code: f.code.clone(),
                        line: f.line,
                        column: f.column,
                    });
                }
            }
            "AE2002" if dialect == Dialect::Compose && f.message.starts_with("Import `") => {
                let (ls, le) = line_range(src, start);
                let line = src[ls..le].trim();
                let Some(path) = line.strip_prefix("import ") else { continue };
                let path = path.trim_end_matches(';').trim();
                let (target_path, alias) = match path.split_once(" as ") {
                    Some((p, a)) => (p.trim(), Some(a.trim())),
                    None => (path, None),
                };
                let simple =
                    alias.unwrap_or_else(|| target_path.rsplit('.').next().unwrap_or(target_path));
                if simple == "*" || simple.is_empty() || used_outside(src, simple, (ls, le)) {
                    continue;
                }
                edits.push(Edit {
                    start: ls,
                    end: le,
                    text: String::new(),
                    code: f.code.clone(),
                    line: f.line,
                    column: f.column,
                });
            }
            _ => {}
        }
    }
    // Apply from the end, dropping overlaps.
    edits.sort_by(|a, b| b.start.cmp(&a.start).then(b.end.cmp(&a.end)));
    let mut kept: Vec<Edit> = Vec::new();
    for e in edits {
        if kept.last().is_some_and(|k| e.end > k.start) || kept.iter().any(|k| k == &e) {
            continue;
        }
        kept.push(e);
    }
    kept
}

fn apply(src: &str, edits: &[Edit]) -> String {
    let mut out = src.to_owned();
    for e in edits {
        out.replace_range(e.start..e.end, &e.text);
    }
    out
}

/// Fixes `src` as `dialect`, up to `max_rounds` compile rounds.
pub fn fix(dialect: Dialect, src: &str, path: &Path, profile: &str, max_rounds: usize) -> Outcome {
    fix_with_resolve_dir(dialect, src, path, None, profile, max_rounds)
}

/// Fixes `src` as `dialect` with an optional explicit `resolve_dir` override.
pub fn fix_with_resolve_dir(
    dialect: Dialect,
    src: &str,
    path: &Path,
    resolve_dir: Option<&Path>,
    profile: &str,
    max_rounds: usize,
) -> Outcome {
    fix_with_options(dialect, src, path, resolve_dir, profile, max_rounds, false)
}

/// [`fix_with_resolve_dir`], optionally in standalone mode (`--standalone`): an icon outside
/// Aether's cross-platform catalog is valid native code there, so `AE1093` is neither fixed nor
/// reported.
pub fn fix_with_options(
    dialect: Dialect,
    src: &str,
    path: &Path,
    resolve_dir: Option<&Path>,
    profile: &str,
    max_rounds: usize,
    standalone: bool,
) -> Outcome {
    let compile_visible = |text: &str| {
        let (ok, mut found) = compile_with_resolve_dir(dialect, text, path, resolve_dir, profile);
        if standalone {
            found.retain(|f| f.code != "AE1093");
        }
        (ok, found)
    };
    let (compiled_before, mut findings) = compile_visible(src);
    let mut compiled = compiled_before;
    let mut source = src.to_owned();
    let mut applied = Vec::new();
    let mut rounds = 0;
    let fixed_count =
        |fs: &[Finding]| fs.iter().filter(|f| FIXED_CODES.contains(&f.code.as_str())).count();
    let error_count = |fs: &[Finding]| fs.iter().filter(|f| f.is_error).count();
    while rounds < max_rounds {
        let mut edits = propose(dialect, &source, &findings);
        if edits.is_empty() {
            break;
        }
        rounds += 1;
        let better = |ok: bool, next: &[Finding], findings: &[Finding]| {
            (ok || !compiled)
                && error_count(next) <= error_count(findings)
                && fixed_count(next) < fixed_count(findings)
        };
        let mut candidate = apply(&source, &edits);
        let (mut ok, mut next) = compile_visible(&candidate);
        if !better(ok, &next, &findings) {
            // One edit that does not help sinks the round: keep the first that does, alone.
            let single = edits.iter().find_map(|e| {
                let c = apply(&source, std::slice::from_ref(e));
                let (o, n) = compile_visible(&c);
                better(o, &n, &findings).then(|| (e.clone(), c, o, n))
            });
            let Some((e, c, o, n)) = single else { break };
            edits = vec![e];
            candidate = c;
            ok = o;
            next = n;
        }
        for e in edits.iter().rev() {
            applied.push(Applied {
                code: e.code.clone(),
                line: e.line,
                column: e.column,
                before: source[e.start..e.end].to_owned(),
                after: e.text.clone(),
            });
        }
        source = candidate;
        compiled = ok;
        findings = next;
    }
    Outcome { source, compiled_before, compiled, rounds, applied, findings }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_names_take_their_catalog_variant() {
        let swift = r#"Image(systemName: "arrow.up.circle.fill")"#;
        let (s, e, t) = icon_fix_in(swift, None).expect("fix");
        assert_eq!((&swift[s..e], t.as_str()), ("arrow.up.circle.fill", "arrow.up"));
        assert_eq!(icon_fix_in(r#"Image(systemName: "lock.shield.fill")"#, None), None);
        assert_eq!(icon_fix_in(r#"Image(systemName: "airplane")"#, None), None);
        // The finding's quoted name picks the icon among the span's strings.
        let label = r#"Label("Trips", systemImage: "airplane.circle.fill")"#;
        let (s, e, t) =
            icon_fix_in(label, quoted_name("Icon `airplane.circle.fill` is not in the catalog."))
                .expect("fix");
        assert_eq!((&label[s..e], t.as_str()), ("airplane.circle.fill", "airplane"));
        let material = aether_common::icons::table()
            .entries()
            .map(|(_, e)| e.material.clone())
            .find(|m| m.contains('_'))
            .expect("a two-word material name");
        let camel = snake_to_camel(&material);
        let kt = format!("Icon(Icons.Filled.{camel}Outlined, contentDescription = null)");
        let (s, e, t) = icon_fix_in(&kt, Some("Icons.Filled.X")).expect("fix");
        assert_eq!((&kt[s..e], t.as_str()), (format!("{camel}Outlined").as_str(), camel.as_str()));
        let dart = format!("Icon(Icons.{material}_outlined)");
        // Flutter draws `_outlined` itself: a known member yields no edit here only if the
        // catalog knows it; the variant maps to the catalog name.
        let (s, e, t) = icon_fix_in(&dart, None).expect("fix");
        assert_eq!(
            (&dart[s..e], t.as_str()),
            (format!("{material}_outlined").as_str(), material.as_str())
        );
    }

    #[test]
    fn unused_platform_imports_are_removed_and_used_ones_kept() {
        let src =
            "import android.graphics.Paint\nimport androidx.compose.runtime.*\n\nfun f() {}\n";
        let f = Finding {
            code: "AE2002".into(),
            is_error: true,
            warning_or_worse: true,
            message: "Import `android.graphics.Paint` is platform-specific and not allowed.".into(),
            suggestion: None,
            line: 1,
            column: 1,
            offset: 0,
            len: 29,
        };
        let edits = propose(Dialect::Compose, src, std::slice::from_ref(&f));
        assert_eq!(apply(src, &edits), "import androidx.compose.runtime.*\n\nfun f() {}\n");
        let used = format!("{src}val p = Paint()\n");
        assert!(propose(Dialect::Compose, &used, std::slice::from_ref(&f)).is_empty());

        let aliased =
            "import android.graphics.Paint as AndroidPaint\nimport androidx.compose.runtime.*\n\nfun f() {}\n";
        let fa = Finding {
            len: 45,
            message: "Import `android.graphics.Paint` is platform-specific and not allowed.".into(),
            ..f
        };
        let edits_unused_alias = propose(Dialect::Compose, aliased, std::slice::from_ref(&fa));
        assert_eq!(
            apply(aliased, &edits_unused_alias),
            "import androidx.compose.runtime.*\n\nfun f() {}\n"
        );
        let used_alias = format!("{aliased}val p = AndroidPaint()\n");
        assert!(propose(Dialect::Compose, &used_alias, &[fa]).is_empty());
    }

    #[test]
    fn symbols_and_single_quoted_icons_take_catalog_variants() {
        let material = aether_common::icons::table()
            .entries()
            .map(|(_, e)| e.material.clone())
            .find(|m| m.contains('_'))
            .expect("a two-word material name");
        let symbols_dart = format!("Icon(Symbols.{material}_outlined)");
        let (s, e, t) = icon_fix_in(&symbols_dart, None).expect("symbols fix");
        assert_eq!(
            (&symbols_dart[s..e], t.as_str()),
            (format!("{material}_outlined").as_str(), material.as_str())
        );
        let single_quoted = "IconName('airplane.circle.fill')";
        let (s2, e2, t2) = icon_fix_in(single_quoted, Some("airplane.circle.fill")).expect("sq");
        assert_eq!((&single_quoted[s2..e2], t2.as_str()), ("airplane.circle.fill", "airplane"));
    }

    #[test]
    fn a_swift_file_loses_its_unknown_icon_variant() {
        let dir = std::env::temp_dir().join(format!("aether_fix_dialects_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
        let path = dir.join("Up.swift");
        let src = r#"import SwiftUI

struct Up: View {
    var body: some View {
        Image(systemName: "airplane.circle.fill")
    }
}
"#;
        // (`arrow.up.circle.fill` needs no fix: `Image(systemName:)` lowers it to the catalog's
        // `arrow_up`, which every platform draws.)
        let out = fix(Dialect::Swift, src, &path, "parity", 4);
        assert!(out.compiled_before && out.compiled);
        assert!(out.source.contains(r#"Image(systemName: "airplane")"#), "{}", out.source);
        assert_eq!(out.applied.len(), 1);
        assert!(!out.findings.iter().any(|f| f.code == "AE1093"));
        // Standalone: any SF Symbol is valid native SwiftUI, so nothing is rewritten or reported.
        let kept = fix_with_options(Dialect::Swift, src, &path, None, "parity", 4, true);
        assert_eq!(kept.source, src);
        assert!(kept.applied.is_empty());
        assert!(!kept.findings.iter().any(|f| f.code == "AE1093"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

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

//! Machine-applicable edits, and [`fix_source`], the loop behind
//! `aether fix` that applies them.
//!
//! A finding carries an edit ([`CodeReplacement`]) only when applying it
//! cannot change what the author evidently meant. The edits made here:
//!
//! * **JSX text the parser cannot read** (AE1001): `x < 5`, `a -> b`, a stray `}`, and TeX math
//!   whose braces JSX reads as expressions (`$\frac{a}{b}$`, `f_{s,\max}`). The characters are
//!   kept as text by turning them into a string expression child (`x {"<"} 5`). An edit is
//!   attached only when it is *proved*: every hazard in the file is planned, the planned file
//!   parses cleanly, and each edit is a string-literal JSX child whose value is exactly the
//!   characters it replaced -- so it renders what was written.
//! * **Math markup that parses but renders wrong** (AE1101): `$x^{2}$` renders `x2`. Same edit,
//!   same proof.
//! * **A component used but not imported** (AE1047): the import its one exporting module offers
//!   (see `Lowerer::missing_import_replacement`).
//! * **`attr="default"`** where the attribute has no such word (AE1066): leaving the attribute
//!   out is the default.
//!
//! Nothing here is applied by the compiler itself: a compile is a function of
//! its source. [`fix_source`] applies the edits and recompiles, and keeps a
//! round only when the result is no worse.

use std::collections::HashMap;
use std::path::Path;

use aether_common::CodeReplacement;
use aether_web_ssr::{AetherDiagnostic, DiagnosticCode, DiagnosticSeverity, DiagnosticSink, LineIndex};
use oxc_allocator::{Allocator, Vec as ArenaVec};
use oxc_ast::ast::{
    ImportDeclarationSpecifier, JSXChild, JSXExpression, Program, Statement,
};
use oxc_ast_visit::{walk, Visit};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType};
use serde::Serialize;

use crate::driver::{compile, CompileOptions, Source};
use crate::resolver::FileResolver;

/// The most syntax hazards [`plan_parse_fixes`] chains through in one file.
/// Each costs a parse; a file with more is left to the author.
const MAX_PLANNED_PARSE_FIXES: usize = 64;

/// One parse-error edit [`plan_parse_fixes`] proved.
pub(crate) struct ParseFix {
    /// The edit, in the coordinates of the text it was planned for.
    pub(crate) edit: CodeReplacement,
    /// What was wrong, for the finding's message.
    pub(crate) what: &'static str,
}

/// A candidate edit for the first parse error of a text.
struct Candidate {
    edit: CodeReplacement,
    what: &'static str,
    /// The characters the edit keeps as text: the value its string-literal
    /// child must have.
    text: String,
}

/// `s` as a JavaScript string literal (JSON is one).
fn js_string(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| format!("\"{}\"", s.replace(['"', '\\'], "")))
}

/// The edit that turns `source[start..end]`, written as JSX text, into a
/// string expression child with exactly those characters.
fn keep_as_text(source: &str, start: usize, end: usize) -> Option<(CodeReplacement, String)> {
    let text = source.get(start..end)?.to_owned();
    // Entities decode in JSX text but not in a string, and line breaks fold;
    // a `<` would have been a tag. Those are not the characters written.
    if text.is_empty() || text.contains(['\n', '\r', '&', '<']) && text != "<" {
        return None;
    }
    let replacement_text = format!("{{{}}}", js_string(&text));
    Some((CodeReplacement { start_offset: start, end_offset: end, replacement_text }, text))
}

/// The earliest parse error of `text`: its offset and message.
pub(crate) fn first_parse_error(text: &str, source_type: SourceType) -> Option<(usize, String)> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, text, source_type).parse();
    parsed
        .diagnostics
        .iter()
        .map(|d| (d.labels.first().map_or(0, |l| l.offset() as usize), d.to_string()))
        .min_by_key(|(offset, _)| *offset)
}

/// Every string-literal JSX child of `text` by start offset, or `None` when
/// `text` does not parse cleanly.
pub(crate) fn jsx_child_strings(text: &str, source_type: SourceType) -> Option<HashMap<usize, String>> {
    struct Strings(HashMap<usize, String>);
    impl<'a> Visit<'a> for Strings {
        fn visit_jsx_children(&mut self, it: &ArenaVec<'a, JSXChild<'a>>) {
            for child in it.iter() {
                if let JSXChild::ExpressionContainer(ec) = child {
                    if let JSXExpression::StringLiteral(s) = &ec.expression {
                        self.0.insert(ec.span.start as usize, s.value.to_string());
                    }
                }
            }
            walk::walk_jsx_children(self, it);
        }
    }
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, text, source_type).parse();
    if !parsed.diagnostics.is_empty() {
        return None;
    }
    let mut strings = Strings(HashMap::new());
    strings.visit_program(&parsed.program);
    Some(strings.0)
}

/// The start of the TeX command (`\frac`) `text` ends with, if any.
fn trailing_tex_command(text: &str) -> Option<usize> {
    let letters = text.bytes().rev().take_while(u8::is_ascii_alphabetic).count();
    let backslash = text.len().checked_sub(letters + 1)?;
    (letters > 0 && text.as_bytes()[backslash] == b'\\').then_some(backslash)
}

/// The bounds of the line of `text` holding `offset`, clipped below at `floor`.
fn line_bounds(text: &str, offset: usize, floor: usize) -> (usize, usize) {
    let start = text[..offset].rfind('\n').map_or(0, |i| i + 1).max(floor);
    let end = text[offset..].find('\n').map_or(text.len(), |i| offset + i);
    (start, end)
}

/// The unescaped `$` / `$$` math delimiters of `text[start..end]`, as
/// `(offset, length)`.
fn math_delimiters(text: &str, start: usize, end: usize) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = start;
    while i < end {
        if bytes[i] == b'$' && (i == 0 || bytes[i - 1] != b'\\') {
            let len = if i + 1 < end && bytes[i + 1] == b'$' { 2 } else { 1 };
            out.push((i, len));
            i += len;
        } else {
            i += 1;
        }
    }
    out
}

/// The `$...$` (or `$$...$$`) span on `offset`'s line that holds `offset`.
fn math_segment(text: &str, offset: usize, floor: usize) -> Option<(usize, usize)> {
    let (line_start, line_end) = line_bounds(text, offset, floor);
    let delims = math_delimiters(text, line_start, line_end);
    let mut k = 0;
    while k < delims.len() {
        let (open, len) = delims[k];
        let close = (k + 1..delims.len()).find(|&j| delims[j].1 == len)?;
        let end = delims[close].0 + len;
        if open <= offset && offset < end {
            return Some((open, end));
        }
        k = close + 1;
    }
    None
}

/// The `{...}` group on `offset`'s line that opened the expression the
/// parser failed in, when TeX evidently opened it (`^{`, `_{`, `}{`, `\cmd{`).
fn tex_brace_group(text: &str, offset: usize, floor: usize) -> Option<(usize, usize)> {
    let (line_start, line_end) = line_bounds(text, offset, floor);
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut open = None;
    let scan_end = if bytes.get(offset) == Some(&b'{') { offset + 1 } else { offset };
    for i in (line_start..scan_end.min(line_end)).rev() {
        match bytes[i] {
            b'}' => depth += 1,
            b'{' if depth == 0 => {
                open = Some(i);
                break;
            }
            b'{' => depth -= 1,
            _ => {}
        }
    }
    let open = open?;
    let before = &text[line_start..open];
    let opened_by_tex = before.ends_with(['^', '_', '}']) || trailing_tex_command(before).is_some();
    if !opened_by_tex {
        return None;
    }
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate().take(line_end).skip(open) {
        match b {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((open, i + 1));
                }
            }
            _ => {}
        }
    }
    None
}

/// The edits that might fix the parse error at `offset` (message `message`)
/// in `text`, most specific first. None starts before `floor`, the end of
/// the last edit planned.
fn candidates(text: &str, offset: usize, message: &str, floor: usize) -> Vec<Candidate> {
    let mut out = Vec::new();
    if offset < floor || offset > text.len() {
        return out;
    }
    let mut push = |range: Option<(usize, usize)>, what: &'static str| {
        if let Some((edit, kept)) = range.and_then(|(s, e)| keep_as_text(text, s, e)) {
            out.push(Candidate { edit, what, text: kept });
        }
    };
    // `>` and `}` cannot be JSX text (the lexer's "Did you mean `{'>'}`").
    if message.contains("Did you mean `{'") && matches!(text.as_bytes().get(offset), Some(b'>' | b'}'))
    {
        push(Some((offset, offset + 1)), "a `>` or `}` written as JSX text");
    }
    push(math_segment(text, offset, floor), "TeX math written as JSX text, whose braces JSX reads as expressions");
    push(tex_brace_group(text, offset, floor), "TeX braces written as JSX text, which JSX reads as an expression");
    // `x < 5`: the `<` opened a tag the next token cannot name. The parser
    // points at the `<` or at the token after it.
    let bytes = text.as_bytes();
    let mut p = if bytes.get(offset) == Some(&b'<') { offset + 1 } else { offset };
    while p > floor && matches!(bytes[p - 1], b' ' | b'\t') {
        p -= 1;
    }
    if p > floor
        && bytes[p - 1] == b'<'
        && matches!(bytes.get(p), Some(b' ' | b'\t' | b'=' | b'0'..=b'9'))
    {
        push(Some((p - 1, p)), "a `<` written as JSX text, which opens a tag");
    }
    out
}

/// The edits that make `source` parse, each keeping the characters of a
/// JSX-text hazard as text -- or none, when not every parse error is such a
/// hazard or the result cannot be proved (see the module docs). The edits
/// are in `source`'s coordinates, in source order, and do not overlap.
pub(crate) fn plan_parse_fixes(source: &str, source_type: SourceType) -> Vec<ParseFix> {
    let mut current = source.to_owned();
    let mut planned: Vec<Candidate> = Vec::new();
    let mut floor = 0usize;
    for _ in 0..MAX_PLANNED_PARSE_FIXES {
        let Some((offset, message)) = first_parse_error(&current, source_type) else {
            break;
        };
        let mut chosen = None;
        for candidate in candidates(&current, offset, &message, floor) {
            let (next, _) =
                CodeReplacement::apply_all(&current, std::slice::from_ref(&candidate.edit));
            let edited_end = candidate.edit.start_offset + candidate.edit.replacement_text.len();
            let progressed = match first_parse_error(&next, source_type) {
                None => true,
                Some((next_offset, _)) => next_offset >= edited_end,
            };
            if progressed {
                chosen = Some((candidate, next, edited_end));
                break;
            }
        }
        let Some((candidate, next, edited_end)) = chosen else {
            return Vec::new();
        };
        planned.push(candidate);
        current = next;
        floor = edited_end;
    }
    if planned.is_empty() {
        return Vec::new();
    }
    // The proof: the planned text parses, and each edit is a JSX child whose
    // string value is exactly the characters it replaced.
    let Some(strings) = jsx_child_strings(&current, source_type) else {
        return Vec::new();
    };
    if planned.iter().any(|c| strings.get(&c.edit.start_offset) != Some(&c.text)) {
        return Vec::new();
    }
    // Back to `source`'s coordinates: each edit lies after the ones before it.
    let mut shift: isize = 0;
    planned
        .into_iter()
        .map(|c| {
            let len = c.edit.end_offset - c.edit.start_offset;
            let start = (c.edit.start_offset as isize - shift) as usize;
            shift += c.edit.replacement_text.len() as isize - len as isize;
            ParseFix {
                edit: CodeReplacement {
                    start_offset: start,
                    end_offset: start + len,
                    replacement_text: c.edit.replacement_text,
                },
                what: c.what,
            }
        })
        .collect()
}

/// The suggested fix and explanation of an AE1001 that carries `fix`.
pub(crate) fn parse_fix_wording(fix: &ParseFix, source: &str) -> (String, String) {
    let written = source.get(fix.edit.start_offset..fix.edit.end_offset).unwrap_or("");
    (
        format!("Write `{written}` as `{}` (`aether fix` applies this).", fix.edit.replacement_text),
        format!(
            "This is {}. A string expression child keeps exactly the characters written.",
            fix.what
        ),
    )
}

/// The AE1001 findings for the hazards after the first that [`plan_parse_fixes`]
/// planned: the parser stops at the first, so these would be the next ones.
pub(crate) fn later_parse_fix_diagnostics(
    fixes: &[ParseFix],
    source: &str,
    line_index: &LineIndex<'_>,
    file_path: &str,
) -> Vec<AetherDiagnostic> {
    fixes
        .iter()
        .skip(1)
        .map(|fix| {
            let (suggested, explanation) = parse_fix_wording(fix, source);
            let e = &fix.edit;
            AetherDiagnostic::fatal_code(
                DiagnosticCode::JsxSyntaxError,
                format!("The next syntax error after the one reported first: {}.", fix.what),
                file_path,
            )
            .with_span(line_index.resolve_span(e.start_offset, e.end_offset - e.start_offset))
            .with_explanation(explanation)
            .with_suggested_fix(suggested)
            .with_replacement(e.start_offset, e.end_offset, e.replacement_text.clone())
        })
        .collect()
}

/// AE1101 for TeX math written as JSX text that parses but renders wrong:
/// `$x^{2}$` renders `x2`; `\frac{a}{b}` reads the variables `a` and `b`.
///
/// A `{...}` child is math when TeX evidently opened it: the text before it
/// ends with a command (`\frac`), or with `^` / `_` inside an open `$`
/// span; or it directly follows such a child (`}{`). `Total: ${total}` is
/// not -- a `$` before a brace is a price. Each finding's edit is proved the
/// way [`plan_parse_fixes`] proves its own.
pub(crate) fn math_markup_diagnostics(
    program: &Program<'_>,
    source: &str,
    source_type: SourceType,
    file_path: &str,
) -> Vec<AetherDiagnostic> {
    if !source.contains(['\\', '$']) {
        return Vec::new();
    }
    struct Finder<'s> {
        source: &'s str,
        found: Vec<(usize, usize)>,
    }
    impl<'a> Visit<'a> for Finder<'_> {
        fn visit_jsx_children(&mut self, it: &ArenaVec<'a, JSXChild<'a>>) {
            self.found.extend(math_runs(self.source, it));
            walk::walk_jsx_children(self, it);
        }
    }
    let mut finder = Finder { source, found: Vec::new() };
    finder.visit_program(program);
    if finder.found.is_empty() {
        return Vec::new();
    }
    let line_index = LineIndex::new(source);
    let mut out = Vec::new();
    for (start, end) in finder.found {
        let Some((edit, text)) = keep_as_text(source, start, end) else {
            continue;
        };
        let (edited, _) = CodeReplacement::apply_all(source, std::slice::from_ref(&edit));
        let proved = jsx_child_strings(&edited, source_type)
            .is_some_and(|strings| strings.get(&start) == Some(&text));
        if !proved {
            continue;
        }
        let shown: String = text.chars().take(80).collect();
        out.push(
            AetherDiagnostic::warning_code(
                DiagnosticCode::MathMarkupInJsxText,
                format!("`{shown}` is TeX math written as JSX text: JSX reads each `{{...}}` in it as a JavaScript expression, not as braces."),
                file_path,
            )
            .with_span(line_index.resolve_span(start, end - start))
            .with_explanation("In JSX text `{` and `}` delimit expressions, so `x^{2}` renders `x2` and `\\frac{a}{b}` reads the variables `a` and `b`. A string expression child keeps every character.")
            .with_suggested_fix(format!("Write it as `{}` (`aether fix` applies this).", edit.replacement_text))
            .with_replacement(edit.start_offset, edit.end_offset, edit.replacement_text),
        );
    }
    out
}

/// The math spans (byte ranges of `source`) in one list of JSX children.
fn math_runs(source: &str, children: &[JSXChild<'_>]) -> Vec<(usize, usize)> {
    let raw = |child: &JSXChild<'_>| {
        let span = child.span();
        source.get(span.start as usize..span.end as usize).unwrap_or("")
    };
    let is_math_brace = |child: &JSXChild<'_>| {
        matches!(child, JSXChild::ExpressionContainer(ec)
            if !matches!(ec.expression, JSXExpression::StringLiteral(_) | JSXExpression::EmptyExpression(_)))
    };
    let mut out = Vec::new();
    // Text before index `i` since the last span taken, as offsets of
    // unpaired math delimiters.
    let mut open_dollar: Option<(usize, usize)> = None;
    let mut i = 0;
    while i < children.len() {
        let child = &children[i];
        if let JSXChild::Text(text) = child {
            for d in math_delimiters(source, text.span.start as usize, text.span.end as usize) {
                open_dollar = if open_dollar.is_some() { None } else { Some(d) };
            }
            i += 1;
            continue;
        }
        let prev_text = i.checked_sub(1).and_then(|p| match &children[p] {
            JSXChild::Text(t) if t.span.end == child.span().start => Some(raw(&children[p])),
            _ => None,
        });
        let Some(before) = prev_text.filter(|_| is_math_brace(child)) else {
            if !matches!(child, JSXChild::ExpressionContainer(_)) {
                open_dollar = None;
            }
            i += 1;
            continue;
        };
        let command = trailing_tex_command(before);
        let script = before.ends_with(['^', '_']);
        // The run of braces that touch: `\frac{a}{b}`.
        let mut last = i;
        while last + 1 < children.len()
            && is_math_brace(&children[last + 1])
            && children[last + 1].span().start == children[last].span().end
        {
            last += 1;
        }
        let in_dollar = open_dollar.filter(|_| command.is_some() || script).and_then(|(open, _)| {
            // The closing delimiter, in later text with only braces between.
            for (k, later) in children.iter().enumerate().skip(last + 1) {
                match later {
                    JSXChild::Text(t) => {
                        return math_delimiters(source, t.span.start as usize, t.span.end as usize)
                            .first()
                            .map(|&(at, len)| (open, at + len, k));
                    }
                    JSXChild::ExpressionContainer(_) => {}
                    _ => return None,
                }
            }
            None
        });
        if let Some((start, end, k)) = in_dollar {
            out.push((start, end));
            // The rest of the text holding the closing delimiter may open
            // another span.
            open_dollar = None;
            let rest_end = children[k].span().end as usize;
            for d in math_delimiters(source, end, rest_end) {
                open_dollar = if open_dollar.is_some() { None } else { Some(d) };
            }
            i = k + 1;
            continue;
        }
        if let Some(at) = command {
            let start = children[i - 1].span().start as usize + at;
            out.push((start, children[last].span().end as usize));
        }
        i = last + 1;
    }
    out
}

/// The edit that imports `name` from `specifier` into `program`: appended
/// to an existing named import of that module, or as a new import after the
/// last one.
pub(crate) fn import_insertion(
    program: &Program<'_>,
    specifier: &str,
    name: &str,
    default: bool,
) -> CodeReplacement {
    let mut last_import_end = None;
    for statement in &program.body {
        let Statement::ImportDeclaration(decl) = statement else {
            continue;
        };
        last_import_end = Some(decl.span.end as usize);
        if default || decl.source.value != specifier || !decl.import_kind.is_value() {
            continue;
        }
        let Some(specifiers) = &decl.specifiers else {
            continue;
        };
        if specifiers.iter().any(|s| matches!(s, ImportDeclarationSpecifier::ImportNamespaceSpecifier(_))) {
            continue;
        }
        let last_named = specifiers.iter().rev().find_map(|s| match s {
            ImportDeclarationSpecifier::ImportSpecifier(named) => Some(named.span.end as usize),
            _ => None,
        });
        if let Some(at) = last_named {
            return CodeReplacement {
                start_offset: at,
                end_offset: at,
                replacement_text: format!(", {name}"),
            };
        }
    }
    let quoted = if specifier.contains(['\'', '\\']) {
        js_string(specifier)
    } else {
        format!("'{specifier}'")
    };
    let statement = if default {
        format!("import {name} from {quoted};")
    } else {
        format!("import {{ {name} }} from {quoted};")
    };
    match last_import_end {
        Some(at) => CodeReplacement {
            start_offset: at,
            end_offset: at,
            replacement_text: format!("\n{statement}"),
        },
        None => CodeReplacement { start_offset: 0, end_offset: 0, replacement_text: format!("{statement}\n") },
    }
}

/// The edit that removes the import specifier that binds `local` from
/// `program`: the whole declaration (and its line break) when it is the
/// only specifier, otherwise the specifier and one comma beside it.
pub(crate) fn import_specifier_removal(
    program: &Program<'_>,
    source: &str,
    local: &str,
) -> Option<CodeReplacement> {
    for statement in &program.body {
        let Statement::ImportDeclaration(decl) = statement else {
            continue;
        };
        let Some(specifiers) = &decl.specifiers else {
            continue;
        };
        let Some(at) = specifiers.iter().position(|s| match s {
            ImportDeclarationSpecifier::ImportSpecifier(named) => named.local.name == local,
            _ => false,
        }) else {
            continue;
        };
        let span = |i: usize| specifiers[i].span();
        let (start, end) = if specifiers.len() == 1 {
            let start = decl.span.start as usize;
            let mut end = decl.span.end as usize;
            if source.as_bytes().get(end) == Some(&b'\n') {
                end += 1;
            }
            (start, end)
        } else if at + 1 < specifiers.len() {
            (span(at).start as usize, span(at + 1).start as usize)
        } else {
            (span(at - 1).end as usize, span(at).end as usize)
        };
        return Some(CodeReplacement {
            start_offset: start,
            end_offset: end,
            replacement_text: String::new(),
        });
    }
    None
}

/// The edit that deletes `attribute="default"` (or `'default'`, `{"default"}`)
/// starting at `start` in `source`, with the blanks before it.
pub(crate) fn default_attribute_removal(
    source: &str,
    start: usize,
    attribute: &str,
) -> Option<CodeReplacement> {
    let rest = source.get(start..)?;
    let written = [
        format!("{attribute}=\"default\""),
        format!("{attribute}='default'"),
        format!("{attribute}={{\"default\"}}"),
        format!("{attribute}={{'default'}}"),
    ]
    .into_iter()
    .find(|w| rest.starts_with(w.as_str()))?;
    let bytes = source.as_bytes();
    let mut from = start;
    while from > 0 && matches!(bytes[from - 1], b' ' | b'\t') {
        from -= 1;
    }
    Some(CodeReplacement {
        start_offset: from,
        end_offset: start + written.len(),
        replacement_text: String::new(),
    })
}

/// How far [`fix_source`] goes.
#[derive(Clone, Debug)]
pub struct FixOptions {
    /// The most compile-apply rounds. A round applies every edit the compile
    /// found at once; later rounds pick up what the previous edits revealed.
    pub max_rounds: usize,
}

impl Default for FixOptions {
    fn default() -> Self {
        Self { max_rounds: 8 }
    }
}

/// One edit [`fix_source`] applied.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AppliedFix {
    /// The round (1-based) that applied it.
    pub round: usize,
    /// The finding's code (`AE1001`, ...).
    pub code: String,
    /// Where, in the text of that round: 1-based line and column.
    pub line: usize,
    pub column: usize,
    /// The finding's message.
    pub message: String,
    /// The text replaced, and what replaced it.
    pub before: String,
    pub after: String,
}

/// What [`fix_source`] did.
#[derive(Clone, Debug)]
pub struct FixOutcome {
    /// The fixed source (the input when nothing applied).
    pub source: String,
    /// Every edit applied, in order.
    pub applied: Vec<AppliedFix>,
    /// Whether the input compiled, and whether `source` does.
    pub compiled_before: bool,
    pub compiled: bool,
    /// Rounds that applied something.
    pub rounds: usize,
    /// The findings of the last compile of `source`.
    pub diagnostics: Vec<AetherDiagnostic>,
}

/// How good a compile is: compiled beats lowered-with-errors beats did not
/// parse; then fewer errors.
fn compile_rank(compiled: bool, diagnostics: &[AetherDiagnostic]) -> (u8, std::cmp::Reverse<usize>) {
    let stage = if compiled {
        2
    } else if diagnostics.iter().any(|d| d.code == DiagnosticCode::JsxSyntaxError.as_str()) {
        0
    } else {
        1
    };
    let errors = diagnostics.iter().filter(|d| d.severity >= DiagnosticSeverity::Error).count();
    (stage, std::cmp::Reverse(errors))
}

fn compile_once(
    path: &Path,
    text: &str,
    resolver: &dyn FileResolver,
    opts: &CompileOptions<'_>,
) -> (bool, Vec<AetherDiagnostic>) {
    let mut sink = DiagnosticSink::new();
    let compiled = compile(Source::Text { text, path }, resolver, opts, &mut sink).is_ok();
    (compiled, sink.diagnostics().to_vec())
}

/// Compiles `source` (the contents of `path`), applies every edit its
/// findings carry for `path`, and recompiles, until nothing applies, a
/// round would make the compile worse (it is then not kept), or
/// `fix_opts.max_rounds` is reached. Imports resolve through `resolver` as
/// in [`compile`]; only `path` itself is edited.
pub fn fix_source(
    path: &Path,
    source: &str,
    resolver: &dyn FileResolver,
    opts: &CompileOptions<'_>,
    fix_opts: &FixOptions,
) -> FixOutcome {
    let path_str = path.to_string_lossy();
    let mut current = source.to_owned();
    let (mut compiled, mut diagnostics) = compile_once(path, &current, resolver, opts);
    let compiled_before = compiled;
    let mut applied = Vec::new();
    let mut rounds = 0;
    while rounds < fix_opts.max_rounds {
        let found: Vec<(&AetherDiagnostic, &CodeReplacement)> = diagnostics
            .iter()
            .filter(|d| d.file_path == path_str)
            .filter_map(|d| d.replacement.as_ref().map(|r| (d, r)))
            .collect();
        if found.is_empty() {
            break;
        }
        let edits: Vec<CodeReplacement> = found.iter().map(|(_, r)| (*r).clone()).collect();
        let (next, taken) = CodeReplacement::apply_all(&current, &edits);
        if taken.is_empty() || next == current {
            break;
        }
        let (next_compiled, next_diagnostics) = compile_once(path, &next, resolver, opts);
        if compile_rank(next_compiled, &next_diagnostics) < compile_rank(compiled, &diagnostics) {
            break;
        }
        rounds += 1;
        let line_index = LineIndex::new(&current);
        for i in taken {
            let (finding, edit) = found[i];
            let span = line_index.resolve_span(edit.start_offset, edit.end_offset - edit.start_offset);
            applied.push(AppliedFix {
                round: rounds,
                code: finding.code.clone(),
                line: span.line,
                column: span.column,
                message: finding.message.clone(),
                before: current.get(edit.start_offset..edit.end_offset).unwrap_or("").to_owned(),
                after: edit.replacement_text.clone(),
            });
        }
        current = next;
        compiled = next_compiled;
        diagnostics = next_diagnostics;
    }
    FixOutcome { source: current, applied, compiled_before, compiled, rounds, diagnostics }
}

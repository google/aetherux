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

//! [`compile`] and [`validate`]: the checked entry points. They refuse input over
//! [`Limits`] before any layout, settle a streaming prefix, and report structured
//! [`Diagnostic`]s alongside what was drawn.

use std::borrow::Cow;

use crate::diagnostics::{codes, line_of, Diagnostic, Severity};
use crate::hit::{CompileNote, HitKind, HitTarget};
use crate::scan::{block_effect, scan, statements, BlockEffect};
use crate::svg_primitives::{SvgSink, SvgTextStyle};
use crate::{
    classify_mermaid, compile_mermaid_into_sink_with_palette, mermaid_header_word, MermaidKind,
    MermaidPalette,
};

/// The most a diagram may contain. Input over any limit is refused with an `ML2xx`
/// diagnostic and nothing is drawn: never a partial diagram.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_source_bytes: usize,
    pub max_statements: usize,
    /// Nodes, participants, states, classes, entities, slices or data points.
    pub max_nodes: usize,
    /// Edges, messages or relationships.
    pub max_edges: usize,
    /// Nested blocks (`subgraph`, `loop`, composite states, ...).
    pub max_depth: usize,
}

impl Limits {
    /// 64 KiB of source, 2,000 statements, 500 nodes, 1,000 edges, 64 levels of nesting.
    pub const DEFAULT: Limits = Limits {
        max_source_bytes: 64 * 1024,
        max_statements: 2_000,
        max_nodes: 500,
        max_edges: 1_000,
        max_depth: 64,
    };
}

impl Default for Limits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// How to compile.
#[derive(Debug, Clone, Copy)]
pub struct CompileOptions<'a> {
    /// `"default"`, `"dark"` or `"css-vars"` (ignored when `palette` is set).
    pub theme: &'a str,
    pub palette: Option<&'a MermaidPalette>,
    pub limits: Limits,
    /// The source is a prefix of a diagram still arriving (from a model, say): hold back
    /// its unterminated last line and close the blocks it left open, so every prefix
    /// draws (`ML106`).
    pub streaming: bool,
    /// Report flowchart edges, state transitions and class / ER relationships as
    /// [`HitKind::Edge`] hit targets too. Off by default: hosts that only handle node taps
    /// never see edges.
    pub edge_hits: bool,
}

impl Default for CompileOptions<'_> {
    fn default() -> Self {
        Self {
            theme: "default",
            palette: None,
            limits: Limits::DEFAULT,
            streaming: false,
            edge_hits: false,
        }
    }
}

/// What [`compile`] or [`validate`] found.
#[derive(Debug, Clone, PartialEq)]
pub struct CompileReport {
    pub kind: MermaidKind,
    /// Whether the diagram was drawn into the sink. `false` when the input was empty,
    /// unrecognized, unsupported or over [`Limits`].
    pub drawn: bool,
    pub width: f32,
    pub height: f32,
    /// Nodes drawn (hit targets that are nodes, participants, states, classes, entities,
    /// slices, bars or points), or the scanned estimate when nothing was drawn.
    pub node_count: usize,
    /// Edges, messages or relationships, as scanned.
    pub edge_count: usize,
    pub diagnostics: Vec<Diagnostic>,
}

impl CompileReport {
    fn empty(kind: MermaidKind) -> Self {
        Self {
            kind,
            drawn: false,
            width: 0.0,
            height: 0.0,
            node_count: 0,
            edge_count: 0,
            diagnostics: Vec::new(),
        }
    }

    /// Whether any diagnostic is an error.
    pub fn has_errors(&self) -> bool {
        self.diagnostics.iter().any(Diagnostic::is_error)
    }
}

/// Mermaid header keywords this compiler draws, for "did you mean" suggestions.
const KNOWN_HEADERS: &[&str] = &[
    "flowchart",
    "graph",
    "sequenceDiagram",
    "stateDiagram-v2",
    "classDiagram",
    "erDiagram",
    "pie",
    "xychart-beta",
];

/// Diagrams wider than this are hard to read on a phone (`ML401`).
const VERY_WIDE: f32 = 4096.0;

/// Compiles `code` into `sink` after checking it, and reports what happened.
pub fn compile<S: SvgSink>(sink: &mut S, code: &str, opts: &CompileOptions<'_>) -> CompileReport {
    let mut diagnostics = Vec::new();
    if code.len() > opts.limits.max_source_bytes {
        let mut report = CompileReport::empty(MermaidKind::Unrecognized);
        report.diagnostics.push(source_too_large(code.len(), &opts.limits));
        return report;
    }

    let code = blank_front_matter(code);
    let code: Cow<'_, str> = if opts.streaming {
        let (settled, note) = settle_stream(&code);
        diagnostics.extend(note);
        Cow::Owned(settled.into_owned())
    } else {
        code
    };

    let header = mermaid_header_word(&code);
    if header.is_empty() {
        let mut report = CompileReport::empty(MermaidKind::Unrecognized);
        if !opts.streaming {
            diagnostics.push(
                Diagnostic::new(codes::EMPTY, Severity::Error, "The diagram is empty.")
                    .fix("Start with a diagram type, for example `flowchart TD`."),
            );
        }
        report.diagnostics = diagnostics;
        return report;
    }

    let kind = classify_mermaid(header);
    let header_line = statements(&code).first().map_or(1, |s| s.line);
    match kind {
        MermaidKind::Unrecognized => {
            let mut d = Diagnostic::new(
                codes::UNKNOWN_TYPE,
                Severity::Error,
                format!("`{header}` is not a Mermaid diagram type."),
            )
            .at(header_line, 1);
            if let Some(near) = closest_header(header) {
                d = d.fix(format!("Did you mean `{near}`?"));
            }
            diagnostics.push(d);
            let mut report = CompileReport::empty(kind);
            report.diagnostics = diagnostics;
            return report;
        }
        MermaidKind::Unsupported => {
            diagnostics.push(
                Diagnostic::new(
                    codes::UNSUPPORTED_TYPE,
                    Severity::Warning,
                    format!(
                        "`{header}` diagrams are not supported yet; the source is shown instead."
                    ),
                )
                .at(header_line, 1)
                .fix(
                    "Use flowchart, sequenceDiagram, stateDiagram-v2, classDiagram, erDiagram, \
                     pie or xychart-beta.",
                ),
            );
            let mut report = CompileReport::empty(kind);
            report.diagnostics = diagnostics;
            return report;
        }
        _ => {}
    }

    let scanned = scan(&code, kind);
    let refusals = limit_diagnostics(&scanned, &opts.limits);
    if !refusals.is_empty() {
        let mut report = CompileReport::empty(kind);
        report.node_count = scanned.nodes;
        report.edge_count = scanned.edges;
        diagnostics.extend(refusals);
        report.diagnostics = diagnostics;
        return report;
    }

    if !opts.streaming {
        for block in &scanned.unclosed {
            diagnostics.push(
                Diagnostic::new(
                    codes::UNCLOSED_BLOCK,
                    Severity::Warning,
                    format!("`{}` is never closed.", block.keyword),
                )
                .at(block.line, 1)
                .fix(format!("Add `{}` after its last statement.", block.closer)),
            );
        }
    }
    for st in &scanned.unbalanced {
        diagnostics.push(
            Diagnostic::new(
                codes::UNBALANCED,
                Severity::Warning,
                format!("Unbalanced brackets or quotes in `{}`.", st.text),
            )
            .at(st.line, 1)
            .fix("Close every `[`, `(`, `{` and `\"`."),
        );
    }

    let resolved;
    let palette = match opts.palette {
        Some(p) => p,
        None => {
            resolved = MermaidPalette::resolve(opts.theme, code.trim());
            &resolved
        }
    };
    let seed = if opts.palette.is_some() { palette.card_bg } else { opts.theme };
    let mut tap = Tap {
        inner: sink,
        notes: Vec::new(),
        boxes: Vec::new(),
        node_hits: 0,
        edge_hits: opts.edge_hits,
    };
    let (width, height) =
        compile_mermaid_into_sink_with_palette(&mut tap, code.trim(), palette, seed);

    for note in &tap.notes {
        match note {
            Note::Unread(statement) => diagnostics.push(
                Diagnostic::new(
                    codes::UNREAD_STATEMENT,
                    Severity::Warning,
                    format!("Could not read `{statement}`; it is shown as text."),
                )
                .at(line_of(&code, statement), 1),
            ),
            Note::Link(id) => diagnostics.push(
                Diagnostic::new(
                    codes::LINK_DROPPED,
                    Severity::Warning,
                    format!("The link on `{id}` was dropped: diagrams never navigate."),
                )
                .at(line_of(&code, &format!("click {id}")), 1)
                .fix(format!("Use `click {id} callback` and handle the tap in the app.")),
            ),
        }
    }
    if width > VERY_WIDE {
        diagnostics.push(
            Diagnostic::new(
                codes::VERY_WIDE,
                Severity::Info,
                format!(
                    "The diagram is {} wide; it will be small on a phone.",
                    crate::numfmt::F0(f64::from(width))
                ),
            )
            .fix("Use a top-down direction (`flowchart TD`) or split it."),
        );
    }
    if let Some((a, b)) = first_overlap(&tap.boxes) {
        diagnostics.push(Diagnostic::new(
            codes::OVERLAP,
            Severity::Warning,
            format!("`{a}` and `{b}` overlap."),
        ));
    }

    CompileReport {
        kind,
        drawn: true,
        width,
        height,
        node_count: tap.node_hits,
        edge_count: scanned.edges,
        diagnostics,
    }
}

/// The `ML2xx` errors for `code` over `limits`, without laying anything out: what a host
/// that compiles another way (Aether Markdown, say) checks first.
pub fn check_limits(code: &str, limits: &Limits) -> Vec<Diagnostic> {
    if code.len() > limits.max_source_bytes {
        return vec![source_too_large(code.len(), limits)];
    }
    let code = blank_front_matter(code);
    let kind = classify_mermaid(mermaid_header_word(&code));
    limit_diagnostics(&scan(&code, kind), limits)
}

/// Blanks a leading YAML front matter block (`---` ... `---`, Mermaid's `title` and
/// `config`), keeping every line so diagnostics still count lines from the top. An
/// unterminated block blanks everything: the diagram has not started yet.
fn blank_front_matter(code: &str) -> Cow<'_, str> {
    let mut lines = code.split_inclusive('\n');
    let first_content = code.lines().find(|l| !l.trim().is_empty());
    if first_content.map(str::trim) != Some("---") {
        return Cow::Borrowed(code);
    }
    let mut out = String::with_capacity(code.len());
    let mut fences = 0;
    for line in lines.by_ref() {
        let is_fence = line.trim() == "---";
        if is_fence {
            fences += 1;
        }
        // Keep the line break (and `\r`) so line numbers stay put.
        let ending = if line.ends_with("\r\n") {
            "\r\n"
        } else if line.ends_with('\n') {
            "\n"
        } else {
            ""
        };
        out.push_str(ending);
        if fences == 2 {
            break;
        }
    }
    if fences < 2 {
        return Cow::Owned(out);
    }
    out.extend(lines);
    Cow::Owned(out)
}

fn source_too_large(len: usize, limits: &Limits) -> Diagnostic {
    Diagnostic::new(
        codes::SOURCE_TOO_LARGE,
        Severity::Error,
        format!("The diagram is {len} bytes; the limit is {}.", limits.max_source_bytes),
    )
    .fix("Split it into smaller diagrams.")
}

fn limit_diagnostics(scanned: &crate::scan::Scan<'_>, limits: &Limits) -> Vec<Diagnostic> {
    let checks = [
        (scanned.statements.len(), limits.max_statements, codes::TOO_MANY_STATEMENTS, "statements"),
        (scanned.nodes, limits.max_nodes, codes::TOO_MANY_NODES, "nodes"),
        (scanned.edges, limits.max_edges, codes::TOO_MANY_EDGES, "edges"),
        (scanned.max_depth, limits.max_depth, codes::TOO_DEEP, "levels of nesting"),
    ];
    checks
        .into_iter()
        .filter(|(count, max, ..)| count > max)
        .map(|(count, max, code, what)| {
            Diagnostic::new(
                code,
                Severity::Error,
                format!("The diagram has {count} {what}; the limit is {max}."),
            )
            .fix("Split it into smaller diagrams.")
        })
        .collect()
}

/// Checks `code` as [`compile`] would, drawing into nothing.
pub fn validate(code: &str, opts: &CompileOptions<'_>) -> CompileReport {
    compile(&mut NullSink, code, opts)
}

/// Settles a streaming prefix: holds back an unterminated last line, drops a last
/// statement with unbalanced brackets, and closes open blocks.
fn settle_stream(code: &str) -> (Cow<'_, str>, Option<Diagnostic>) {
    let mut kept = match code.rfind('\n') {
        Some(i) if !code.ends_with('\n') => &code[..=i],
        Some(_) => code,
        // Not even the header is complete yet.
        None => return (Cow::Borrowed(""), None),
    };
    let mut actions: Vec<String> = Vec::new();
    if !code.ends_with('\n') {
        actions.push("held back the unfinished last line".to_string());
    }
    let kind = classify_mermaid(mermaid_header_word(kept));
    if kind == MermaidKind::Flowchart {
        if let Some(last) = statements(kept).last() {
            if !crate::scan::balanced(last.text) {
                // Cut at the start of the statement's line (`last.text` is a slice of `kept`).
                let offset = (last.text.as_ptr() as usize).saturating_sub(kept.as_ptr() as usize);
                let cut = kept[..offset.min(kept.len())].rfind('\n').map_or(0, |i| i + 1);
                kept = &kept[..cut];
                actions.push("dropped a statement with unclosed brackets".to_string());
            }
        }
    }
    let mut stack: Vec<&'static str> = Vec::new();
    for (i, st) in statements(kept).iter().enumerate() {
        if i == 0 {
            continue;
        }
        match block_effect(st.text, kind) {
            BlockEffect::Open(closer) => stack.push(closer),
            BlockEffect::Close => {
                stack.pop();
            }
            BlockEffect::None => {}
        }
    }
    if actions.is_empty() && stack.is_empty() {
        return (Cow::Borrowed(kept), None);
    }
    let mut out = kept.to_string();
    if !stack.is_empty() {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        for closer in stack.iter().rev() {
            out.push_str(closer);
            out.push('\n');
        }
        actions.push(format!("closed {} open block(s)", stack.len()));
    }
    let note = Diagnostic::new(
        codes::INCOMPLETE_TAIL,
        Severity::Info,
        format!("Streaming: {}.", actions.join(", ")),
    );
    (Cow::Owned(out), Some(note))
}

/// The known header closest to `word` by edit distance, if it is close.
fn closest_header(word: &str) -> Option<&'static str> {
    let lower = word.to_ascii_lowercase();
    KNOWN_HEADERS
        .iter()
        .map(|h| (edit_distance(&lower, &h.to_ascii_lowercase()), *h))
        .filter(|(d, h)| *d <= (h.len() / 3).max(2))
        .min_by_key(|(d, _)| *d)
        .map(|(_, h)| h)
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != *cb);
            cur[j + 1] = (prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// The first pair of node boxes that overlap by more than a quarter of the smaller one.
fn first_overlap(boxes: &[(String, [f64; 4])]) -> Option<(String, String)> {
    for (i, (a, ra)) in boxes.iter().enumerate() {
        for (b, rb) in &boxes[i + 1..] {
            let w = (ra[0] + ra[2]).min(rb[0] + rb[2]) - ra[0].max(rb[0]);
            let h = (ra[1] + ra[3]).min(rb[1] + rb[3]) - ra[1].max(rb[1]);
            if w <= 0.0 || h <= 0.0 {
                continue;
            }
            let smaller = (ra[2] * ra[3]).min(rb[2] * rb[3]);
            if smaller > 0.0 && w * h > smaller / 4.0 {
                return Some((a.clone(), b.clone()));
            }
        }
    }
    None
}

enum Note {
    Unread(String),
    Link(String),
}

/// Forwards everything to `inner` and keeps what [`compile`] reports on.
struct Tap<'s, S: SvgSink> {
    inner: &'s mut S,
    notes: Vec<Note>,
    /// Boxes of node-like targets that should never overlap (not slices, bars or points).
    boxes: Vec<(String, [f64; 4])>,
    node_hits: usize,
    /// Whether edge targets pass through ([`CompileOptions::edge_hits`]).
    edge_hits: bool,
}

impl<S: SvgSink> SvgSink for Tap<'_, S> {
    fn init_root_svg(&mut self, id: &str, view_box: &str, preserve_aspect_ratio: &str) {
        self.inner.init_root_svg(id, view_box, preserve_aspect_ratio);
    }

    fn push_rect(
        &mut self,
        id: &str,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        rx: f64,
        fill: &str,
        stroke: &str,
        stroke_width: f64,
    ) {
        self.inner.push_rect(id, x, y, w, h, rx, fill, stroke, stroke_width);
    }

    fn push_line(
        &mut self,
        id: &str,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        stroke: &str,
        stroke_width: f64,
        dasharray: Option<&str>,
    ) {
        self.inner.push_line(id, x1, y1, x2, y2, stroke, stroke_width, dasharray);
    }

    fn push_circle(
        &mut self,
        id: &str,
        cx: f64,
        cy: f64,
        r: f64,
        fill: &str,
        stroke: Option<(&str, f64)>,
    ) {
        self.inner.push_circle(id, cx, cy, r, fill, stroke);
    }

    fn push_path(
        &mut self,
        id: &str,
        d: &str,
        fill: &str,
        stroke: Option<(&str, f64)>,
        round_linecap: bool,
        round_linejoin: bool,
    ) {
        self.inner.push_path(id, d, fill, stroke, round_linecap, round_linejoin);
    }

    fn push_dashed_path(
        &mut self,
        id: &str,
        d: &str,
        fill: &str,
        stroke: Option<(&str, f64)>,
        dasharray: Option<&str>,
        round_linecap: bool,
        round_linejoin: bool,
    ) {
        self.inner.push_dashed_path(id, d, fill, stroke, dasharray, round_linecap, round_linejoin);
    }

    fn push_text(
        &mut self,
        id: &str,
        x: f64,
        y: f64,
        text: &str,
        anchor: &str,
        fill: &str,
        font_size: &str,
        font_weight: &str,
        font_family: &str,
    ) {
        self.inner.push_text(id, x, y, text, anchor, fill, font_size, font_weight, font_family);
    }

    fn push_styled_text(
        &mut self,
        id: &str,
        x: f64,
        y: f64,
        text: &str,
        anchor: &str,
        fill: &str,
        font_size: &str,
        font_weight: &str,
        font_family: &str,
        style: SvgTextStyle,
    ) {
        self.inner.push_styled_text(
            id,
            x,
            y,
            text,
            anchor,
            fill,
            font_size,
            font_weight,
            font_family,
            style,
        );
    }

    fn record_hit_target(&mut self, target: &HitTarget<'_>) {
        match target.kind {
            HitKind::Node
            | HitKind::State
            | HitKind::Class
            | HitKind::Entity
            | HitKind::Participant => {
                self.node_hits += 1;
                self.boxes.push((
                    target.id.to_string(),
                    [target.x, target.y, target.width, target.height],
                ));
            }
            HitKind::Slice | HitKind::Bar | HitKind::Point => self.node_hits += 1,
            HitKind::Subgraph | HitKind::Message => {}
            HitKind::Edge if !self.edge_hits => return,
            HitKind::Edge => {}
        }
        self.inner.record_hit_target(target);
    }

    fn record_note(&mut self, note: CompileNote<'_>) {
        match note {
            CompileNote::UnreadStatement(s) => self.notes.push(Note::Unread(s.to_string())),
            CompileNote::DroppedLink { id } => self.notes.push(Note::Link(id.to_string())),
        }
        self.inner.record_note(note);
    }
}

/// Draws nothing ([`validate`]).
struct NullSink;

impl SvgSink for NullSink {
    fn init_root_svg(&mut self, _: &str, _: &str, _: &str) {}
    fn push_rect(
        &mut self,
        _: &str,
        _: f64,
        _: f64,
        _: f64,
        _: f64,
        _: f64,
        _: &str,
        _: &str,
        _: f64,
    ) {
    }
    fn push_line(
        &mut self,
        _: &str,
        _: f64,
        _: f64,
        _: f64,
        _: f64,
        _: &str,
        _: f64,
        _: Option<&str>,
    ) {
    }
    fn push_circle(&mut self, _: &str, _: f64, _: f64, _: f64, _: &str, _: Option<(&str, f64)>) {}
    fn push_path(&mut self, _: &str, _: &str, _: &str, _: Option<(&str, f64)>, _: bool, _: bool) {}
    fn push_text(
        &mut self,
        _: &str,
        _: f64,
        _: f64,
        _: &str,
        _: &str,
        _: &str,
        _: &str,
        _: &str,
        _: &str,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SvgDocument;

    fn codes_of(report: &CompileReport) -> Vec<&'static str> {
        report.diagnostics.iter().map(|d| d.code).collect()
    }

    #[test]
    fn a_clean_diagram_draws_with_no_diagnostics_and_matches_the_unchecked_path() {
        let code = "flowchart LR\n  A[Client] --> B[API]\n  B --> C[(DB)]\n";
        let mut doc = SvgDocument::new();
        let report = compile(&mut doc, code, &CompileOptions::default());
        assert!(report.drawn);
        assert_eq!(report.kind, MermaidKind::Flowchart);
        assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
        assert_eq!((report.node_count, report.edge_count), (3, 2));
        let (plain, w, h) = crate::compile_mermaid_to_svg_string(code, "default");
        assert_eq!(doc.to_svg_string(report.width, report.height), plain);
        assert_eq!((report.width, report.height), (w, h));
    }

    #[test]
    fn empty_unknown_and_unsupported_input_draws_nothing() {
        let r = validate("  \n", &CompileOptions::default());
        assert_eq!((r.drawn, codes_of(&r)), (false, vec![codes::EMPTY]));

        let r = validate("flowchar TD\n  A --> B\n", &CompileOptions::default());
        assert_eq!(codes_of(&r), vec![codes::UNKNOWN_TYPE]);
        assert_eq!(r.diagnostics[0].suggested_fix.as_deref(), Some("Did you mean `flowchart`?"));
        assert_eq!((r.diagnostics[0].line, r.diagnostics[0].column), (1, 1));

        let r = validate("gantt\n  title Plan\n", &CompileOptions::default());
        assert_eq!(codes_of(&r), vec![codes::UNSUPPORTED_TYPE]);
        assert_eq!(r.diagnostics[0].severity, Severity::Warning);
        assert!(!r.drawn);
    }

    #[test]
    fn malformed_edges_and_sequence_lines_emit_unread_diagnostic() {
        let opts = CompileOptions::default();

        let dangling = validate("flowchart LR\n  A -->\n", &opts);
        assert!(
            codes_of(&dangling).contains(&codes::UNREAD_STATEMENT),
            "expected ML103 for dangling edge, got {:?}",
            dangling.diagnostics
        );
        assert_eq!(dangling.node_count, 0, "must not synthesize placeholder Node");

        let bad_arrow = validate("flowchart LR\n  A ===>>> B\n", &opts);
        assert!(
            codes_of(&bad_arrow).contains(&codes::UNREAD_STATEMENT),
            "expected ML103 for malformed ===>>> arrow, got {:?}",
            bad_arrow.diagnostics
        );

        let bad_seq = validate("sequenceDiagram\n  A ??? B\n", &opts);
        assert!(
            codes_of(&bad_seq).contains(&codes::UNREAD_STATEMENT),
            "expected ML103 for unreadable sequence line, got {:?}",
            bad_seq.diagnostics
        );
    }

    #[test]
    fn input_over_the_limits_is_refused_before_layout() {
        let mut big = String::from("flowchart TD\n");
        for i in 0..20 {
            big.push_str(&format!("  N{i} --> N{}\n", i + 1));
        }
        let limits = Limits { max_nodes: 10, max_edges: 5, ..Limits::DEFAULT };
        let mut doc = SvgDocument::new();
        let r = compile(&mut doc, &big, &CompileOptions { limits, ..CompileOptions::default() });
        assert!(!r.drawn);
        assert!(doc.children.is_empty(), "nothing drawn");
        assert_eq!(codes_of(&r), vec![codes::TOO_MANY_NODES, codes::TOO_MANY_EDGES]);
        assert!(r.diagnostics.iter().all(|d| d.aether_code() == Some("AE3002")));

        let huge = "x".repeat(Limits::DEFAULT.max_source_bytes + 1);
        assert_eq!(
            codes_of(&validate(&huge, &CompileOptions::default())),
            vec![codes::SOURCE_TOO_LARGE]
        );

        let mut deep = String::from("flowchart TD\n");
        for i in 0..5 {
            deep.push_str(&format!("subgraph S{i}\n"));
        }
        deep.push_str("A --> B\n");
        for _ in 0..5 {
            deep.push_str("end\n");
        }
        let limits = Limits { max_depth: 4, ..Limits::DEFAULT };
        let r = validate(&deep, &CompileOptions { limits, ..CompileOptions::default() });
        assert_eq!(codes_of(&r), vec![codes::TOO_DEEP]);
    }

    #[test]
    fn check_limits_refuses_without_laying_out() {
        let limits = Limits { max_edges: 1, ..Limits::DEFAULT };
        let codes: Vec<_> =
            check_limits("graph TD\n  A --> B --> C\n", &limits).iter().map(|d| d.code).collect();
        assert_eq!(codes, vec![codes::TOO_MANY_EDGES]);
        assert!(check_limits("graph TD\n  A --> B\n", &Limits::DEFAULT).is_empty());
    }

    #[test]
    fn structural_warnings_have_lines_and_fixes() {
        let r = validate(
            "flowchart TD\n  subgraph Box\n  A[Open --> B\n  ??? what\n  click B href \"https://x\"\n",
            &CompileOptions::default(),
        );
        assert!(r.drawn);
        let by_code = |c| {
            r.diagnostics
                .iter()
                .find(|d| d.code == c)
                .unwrap_or_else(|| panic!("{c}: {:?}", r.diagnostics))
        };
        assert_eq!(by_code(codes::UNCLOSED_BLOCK).line, 2);
        assert_eq!(
            by_code(codes::UNCLOSED_BLOCK).suggested_fix.as_deref(),
            Some("Add `end` after its last statement.")
        );
        assert_eq!(by_code(codes::UNBALANCED).line, 3);
        assert_eq!(by_code(codes::UNREAD_STATEMENT).line, 4);
        assert_eq!(by_code(codes::LINK_DROPPED).line, 5);
        assert!(!r.has_errors());
    }

    #[test]
    fn streaming_holds_back_the_last_line_and_closes_open_blocks() {
        let opts = CompileOptions { streaming: true, ..CompileOptions::default() };
        // Not even a complete header: nothing yet, and no error.
        let r = validate("flowch", &opts);
        assert!(!r.drawn && r.diagnostics.is_empty());

        let r = validate("flowchart TD\n  subgraph Edge\n    A --> B\n    B --> C[Unfin", &opts);
        assert!(r.drawn);
        assert!(!r.has_errors());
        assert_eq!(codes_of(&r), vec![codes::INCOMPLETE_TAIL]);
        assert!(r.diagnostics[0].message.contains("held back"));
        assert!(r.diagnostics[0].message.contains("closed 1 open block"));
        assert_eq!(r.node_count, 2);

        let r = validate("sequenceDiagram\n  loop Every minute\n    A->>B: ping\n", &opts);
        assert!(r.drawn && !r.has_errors(), "{:?}", r.diagnostics);
        assert_eq!(r.edge_count, 1);

        // Windows line endings settle the same way.
        let r = validate("flowchart TD\r\n  A --> B\r\n  B --> C[Unfin\r\n", &opts);
        assert!(r.drawn && !r.has_errors(), "{:?}", r.diagnostics);
        assert_eq!(r.node_count, 2);

        // A complete diagram streams through untouched.
        let done = "flowchart TD\n  A --> B\n";
        let r = validate(done, &opts);
        assert!(r.diagnostics.is_empty());
    }

    #[test]
    fn hit_targets_cover_every_family() {
        /// `(kind, id, label, callback, tooltip)`.
        type Hit = (HitKind, String, String, Option<String>, Option<String>);
        #[derive(Default)]
        struct Hits(Vec<Hit>);
        impl SvgSink for Hits {
            fn init_root_svg(&mut self, _: &str, _: &str, _: &str) {}
            fn push_rect(
                &mut self,
                _: &str,
                _: f64,
                _: f64,
                _: f64,
                _: f64,
                _: f64,
                _: &str,
                _: &str,
                _: f64,
            ) {
            }
            fn push_line(
                &mut self,
                _: &str,
                _: f64,
                _: f64,
                _: f64,
                _: f64,
                _: &str,
                _: f64,
                _: Option<&str>,
            ) {
            }
            fn push_circle(
                &mut self,
                _: &str,
                _: f64,
                _: f64,
                _: f64,
                _: &str,
                _: Option<(&str, f64)>,
            ) {
            }
            fn push_path(
                &mut self,
                _: &str,
                _: &str,
                _: &str,
                _: Option<(&str, f64)>,
                _: bool,
                _: bool,
            ) {
            }
            fn push_text(
                &mut self,
                _: &str,
                _: f64,
                _: f64,
                _: &str,
                _: &str,
                _: &str,
                _: &str,
                _: &str,
                _: &str,
            ) {
            }
            fn record_hit_target(&mut self, t: &HitTarget<'_>) {
                assert!(t.width > 0.0 && t.height > 0.0, "{t:?}");
                // Outlines are closed polygons (or nothing) inside the bounds.
                assert_eq!(t.stroke_slop, 0.0, "{t:?}");
                assert!(t.polygon.is_empty() || t.polygon.len() >= 6, "{t:?}");
                assert_eq!(t.polygon.len() % 2, 0, "{t:?}");
                for p in t.polygon.chunks(2) {
                    assert!(
                        p[0] >= t.x - 1e-6
                            && p[0] <= t.x + t.width + 1e-6
                            && p[1] >= t.y - 1e-6
                            && p[1] <= t.y + t.height + 1e-6,
                        "vertex {p:?} outside {t:?}"
                    );
                }
                self.0.push((
                    t.kind,
                    t.id.to_string(),
                    t.label.to_string(),
                    t.callback.map(str::to_string),
                    t.tooltip.map(str::to_string),
                ));
            }
        }
        let hits = |code: &str| {
            let mut h = Hits::default();
            let r = compile(&mut h, code, &CompileOptions::default());
            assert!(r.drawn, "{code}: {:?}", r.diagnostics);
            h.0
        };
        let has = |v: &[Hit], k: HitKind, id: &str| v.iter().any(|h| h.0 == k && h.1 == id);

        let f = hits("flowchart LR\n  subgraph api[\"API layer\"]\n    A[Client] --> B[Server]\n  end\n  click A openClient \"Open the client\"\n");
        assert!(has(&f, HitKind::Node, "A") && has(&f, HitKind::Node, "B"), "{f:?}");
        assert!(has(&f, HitKind::Subgraph, "api"), "{f:?}");
        let a = f.iter().find(|h| h.1 == "A").unwrap();
        assert_eq!(
            (a.2.as_str(), a.3.as_deref(), a.4.as_deref()),
            ("Client", Some("openClient"), Some("Open the client"))
        );

        let s = hits(
            "sequenceDiagram\n  participant A as Alice\n  actor B\n  A->>B: hello\n  B-->>A: hi\n",
        );
        assert!(has(&s, HitKind::Participant, "A") && has(&s, HitKind::Participant, "B"), "{s:?}");
        assert!(has(&s, HitKind::Message, "message-1") && has(&s, HitKind::Message, "message-2"));
        assert_eq!(s.iter().find(|h| h.1 == "message-1").unwrap().2, "hello");

        let st = hits("stateDiagram-v2\n  [*] --> Idle\n  Idle --> Busy\n  Busy --> [*]\n");
        assert!(has(&st, HitKind::State, "Idle") && has(&st, HitKind::State, "Busy"), "{st:?}");
        assert_eq!(st.len(), 2, "no targets for [*] pseudostates: {st:?}");

        let c = hits("classDiagram\n  Animal <|-- Duck\n");
        assert!(has(&c, HitKind::Class, "Animal") && has(&c, HitKind::Class, "Duck"), "{c:?}");

        let e = hits("erDiagram\n  CUSTOMER ||--o{ ORDER : places\n");
        assert!(has(&e, HitKind::Entity, "CUSTOMER") && has(&e, HitKind::Entity, "ORDER"), "{e:?}");

        // Every outlined flowchart shape stays inside its bounds.
        let shapes = hits("flowchart TD\n  A{Decide} --> B{{Prep}}\n  B --> C>Flag]\n  C --> D[/Up\\]\n  D --> E[\\Down/]\n  E --> F((Hub))\n  F --> G(((Stop)))\n");
        assert_eq!(shapes.len(), 7, "{shapes:?}");

        let p = hits("pie\n  \"Dogs\" : 3\n  \"Cats\" : 1\n");
        assert!(has(&p, HitKind::Slice, "Dogs") && has(&p, HitKind::Slice, "Cats"), "{p:?}");

        let x = hits("xychart-beta\n  x-axis [Jan, Feb]\n  bar [3, 5]\n  line [2, 4]\n");
        assert!(has(&x, HitKind::Bar, "0:Jan") && has(&x, HitKind::Point, "1:Feb"), "{x:?}");
        assert_eq!(x.iter().find(|h| h.1 == "0:Feb").unwrap().2, "Feb: 5");
    }

    /// An owned [`HitTarget`].
    #[derive(Debug, Clone, PartialEq)]
    struct Owned {
        kind: HitKind,
        id: String,
        label: String,
        bounds: [f64; 4],
        polygon: Vec<f64>,
        slop: f64,
        from: Option<String>,
        to: Option<String>,
    }

    /// Records hit targets and notes; draws nothing.
    #[derive(Default)]
    struct Recorder {
        hits: Vec<Owned>,
    }

    impl SvgSink for Recorder {
        fn init_root_svg(&mut self, _: &str, _: &str, _: &str) {}
        fn push_rect(
            &mut self,
            _: &str,
            _: f64,
            _: f64,
            _: f64,
            _: f64,
            _: f64,
            _: &str,
            _: &str,
            _: f64,
        ) {
        }
        fn push_line(
            &mut self,
            _: &str,
            _: f64,
            _: f64,
            _: f64,
            _: f64,
            _: &str,
            _: f64,
            _: Option<&str>,
        ) {
        }
        fn push_circle(
            &mut self,
            _: &str,
            _: f64,
            _: f64,
            _: f64,
            _: &str,
            _: Option<(&str, f64)>,
        ) {
        }
        fn push_path(
            &mut self,
            _: &str,
            _: &str,
            _: &str,
            _: Option<(&str, f64)>,
            _: bool,
            _: bool,
        ) {
        }
        fn push_text(
            &mut self,
            _: &str,
            _: f64,
            _: f64,
            _: &str,
            _: &str,
            _: &str,
            _: &str,
            _: &str,
            _: &str,
        ) {
        }
        fn record_hit_target(&mut self, t: &HitTarget<'_>) {
            self.hits.push(Owned {
                kind: t.kind,
                id: t.id.to_string(),
                label: t.label.to_string(),
                bounds: [t.x, t.y, t.width, t.height],
                polygon: t.polygon.to_vec(),
                slop: t.stroke_slop,
                from: t.from.map(str::to_string),
                to: t.to.map(str::to_string),
            });
        }
    }

    fn record(code: &str, edge_hits: bool) -> (CompileReport, Vec<Owned>) {
        let mut rec = Recorder::default();
        let opts = CompileOptions { edge_hits, ..CompileOptions::default() };
        let report = compile(&mut rec, code, &opts);
        (report, rec.hits)
    }

    fn edges(hits: &[Owned]) -> Vec<(&str, &str, &str, &str)> {
        hits.iter()
            .filter(|h| h.kind == HitKind::Edge)
            .map(|h| {
                (
                    h.id.as_str(),
                    h.label.as_str(),
                    h.from.as_deref().unwrap_or(""),
                    h.to.as_deref().unwrap_or(""),
                )
            })
            .collect()
    }

    #[test]
    fn edges_are_hit_targets_only_when_asked() {
        let code = "flowchart LR\n  A e1@-->|go| B --> C\n  A -.-> D\n  C ~~~ D\n";
        let (_, off) = record(code, false);
        assert!(off.iter().all(|h| h.kind != HitKind::Edge && h.from.is_none()), "{off:?}");

        let (report, on) = record(code, true);
        assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
        // Author ids win; others are their linkStyle index; the invisible `~~~` has none.
        assert_eq!(
            edges(&on),
            vec![("e1", "go", "A", "B"), ("edge-1", "", "B", "C"), ("edge-2", "", "A", "D")]
        );
        // Node counts ignore edges, and every edge comes after every node.
        assert_eq!(report.node_count, 4);
        let first_edge = on.iter().position(|h| h.kind == HitKind::Edge).unwrap();
        assert!(on[first_edge..].iter().all(|h| h.kind == HitKind::Edge), "{on:?}");
        for e in on.iter().filter(|h| h.kind == HitKind::Edge) {
            let [x, y, w, h] = e.bounds;
            assert_eq!(e.slop, crate::layout::EDGE_HIT_SLOP);
            assert!(e.polygon.len() >= 4 && e.polygon.len() % 2 == 0, "{e:?}");
            for p in e.polygon.chunks(2) {
                // The bounds hold the polyline plus the slop on every side.
                assert!(p[0] - e.slop >= x - 1e-9 && p[0] + e.slop <= x + w + 1e-9, "{e:?}");
                assert!(p[1] - e.slop >= y - 1e-9 && p[1] + e.slop <= y + h + 1e-9, "{e:?}");
            }
        }
    }

    #[test]
    fn edge_ids_parse_in_chains_and_metadata_lines_are_not_nodes() {
        let (report, hits) = record(
            "flowchart TD\n  A e1@--> B e2@==> C\n  B e3@-- label --> D\n  e1@{ animate: true }\n",
            true,
        );
        assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
        assert_eq!(
            edges(&hits),
            vec![("e1", "", "A", "B"), ("e2", "", "B", "C"), ("e3", "label", "B", "D")]
        );
        let nodes: Vec<&str> =
            hits.iter().filter(|h| h.kind == HitKind::Node).map(|h| h.id.as_str()).collect();
        assert_eq!(nodes.len(), 4, "no `e1@` or `B e2@` nodes: {nodes:?}");
        assert!(nodes.iter().all(|n| !n.contains('@')), "{nodes:?}");
        // `A@{ shape: ... }` is not an edge's metadata.
        let (_, hits) = record("flowchart TD\n  A --> B\n  X@{ shape: rect }\n", true);
        assert!(hits.iter().any(|h| h.id.contains('X')), "{hits:?}");
    }

    #[test]
    fn transitions_and_relationships_are_edges_too() {
        let (_, st) = record("stateDiagram-v2\n  [*] --> Idle\n  Idle --> Busy : start\n", true);
        assert_eq!(
            edges(&st),
            vec![("edge-0", "", "[*]", "Idle"), ("edge-1", "start", "Idle", "Busy")]
        );
        let (_, class) = record("classDiagram\n  Animal <|-- Duck : is\n", true);
        assert_eq!(edges(&class), vec![("edge-0", "is", "Animal", "Duck")]);
        let (_, er) = record("erDiagram\n  CUSTOMER ||--o{ ORDER : places\n", true);
        assert_eq!(edges(&er), vec![("edge-0", "places", "CUSTOMER", "ORDER")]);
        // A self-loop still has a route.
        let (_, lp) = record("flowchart LR\n  A --> A\n", true);
        assert_eq!(edges(&lp), vec![("edge-0", "", "A", "A")]);
        let e = lp.iter().find(|h| h.kind == HitKind::Edge).unwrap();
        assert!(e.polygon.len() >= 4 && e.bounds[2] > 0.0 && e.bounds[3] > 0.0, "{e:?}");
        // Diagrams without edges are unchanged.
        let (_, pie) = record("pie\n  \"A\" : 1\n", true);
        assert!(edges(&pie).is_empty());
    }

    /// One diagram per family, used by the prefix and adversarial tests.
    const CORPUS: &[&str] = &[
        "flowchart LR\n  subgraph api[\"API\"]\n    A([Client]) -->|gRPC| B{Check}\n  end\n  B e1@-- yes --> C[(DB)]\n  e1@{ animate: true }\n  click C call open() \"Open\"\n",
        "sequenceDiagram\n  autonumber\n  actor U as User\n  U->>+S: login\n  alt ok\n    S-->>-U: token\n  else bad\n    S--xU: denied\n  end\n  Note over U,S: done\n",
        "stateDiagram-v2\n  [*] --> Idle\n  state Busy {\n    [*] --> Work\n    Work --> [*]\n  }\n  Idle --> Busy : start\n  Busy --> [*]\n",
        "classDiagram\n  class Animal {\n    +String name\n    +eat() void\n  }\n  Animal <|-- Duck\n  Zoo \"1\" --> \"*\" Animal : holds\n",
        "erDiagram\n  CUSTOMER ||--o{ ORDER : places\n  ORDER {\n    int id PK\n    string note\n  }\n",
        "pie title Pets\n  \"Dogs\" : 386\n  \"Cats\" : 85.5\n",
        "xychart-beta\n  title \"Sales\"\n  x-axis [Jan, Feb, Mar]\n  y-axis \"Revenue\" 0 --> 100\n  bar [10, 50, 90]\n  line [20, 40, 80]\n",
    ];

    #[test]
    fn every_streaming_prefix_of_the_corpus_draws_without_errors() {
        let opts = CompileOptions { streaming: true, ..CompileOptions::default() };
        for code in CORPUS {
            for (i, _) in code.char_indices().chain([(code.len(), ' ')]) {
                let prefix = &code[..i];
                let r = validate(prefix, &opts);
                assert!(!r.has_errors(), "{prefix:?}: {:?}", r.diagnostics);
                // Drawing the same prefix into a document never panics either.
                let _ = compile(&mut SvgDocument::new(), prefix, &opts);
            }
            let r = validate(code, &CompileOptions::default());
            assert!(r.drawn && r.diagnostics.is_empty(), "{code}: {:?}", r.diagnostics);
        }
    }

    #[test]
    fn adversarial_input_never_panics() {
        let mut cases: Vec<String> = vec![
            "end\n}\n{\n".into(),
            "flowchart TD\n  end\n  end\n  }\n".into(),
            "flowchart TD\n  A[[[[[[[[[[\n".into(),
            "flowchart TD\n  A\"\"\"\"\"\" --> \n".into(),
            "sequenceDiagram\n  ->>: \n  A->>\n  end\n".into(),
            "pie\n  \"x\" : 1e309\n  \"y\" : -5\n  \"z\" : NaN\n".into(),
            "xychart-beta\n  bar [,,,]\n  line [1e308, -1e308]\n".into(),
            "classDiagram\n  <|-- \n  A <|-- \n".into(),
            "erDiagram\n  ||--o{ : \n".into(),
            "stateDiagram-v2\n  --> \n  [*] --> [*]\n".into(),
            "flowchart TD\n  click\n  click A href\n  click B call\n".into(),
            "flowchart TD\n  Ä[Ünïcödé 🚀] --> 漢字\n".into(),
        ];
        cases.push(format!("flowchart TD\n{}", "  A --> B\n".repeat(400)));
        cases.push(format!(
            "flowchart TD\n{}A-->B\n{}",
            "subgraph S\n".repeat(80),
            "end\n".repeat(80)
        ));
        for code in &cases {
            for streaming in [false, true] {
                let opts = CompileOptions { streaming, ..CompileOptions::default() };
                let _ = compile(&mut SvgDocument::new(), code, &opts);
            }
        }
    }

    #[test]
    fn audit_edge_cases_draw_without_false_findings() {
        let clean = |code: &str| {
            let r = validate(code, &CompileOptions::default());
            assert!(r.drawn && r.diagnostics.is_empty(), "{code:?}: {:?}", r.diagnostics);
            r
        };
        // The asymmetric shape opens with `>` and closes with `]`.
        clean("flowchart LR\n  A>Flag] --> B\n");
        // `&` inside a label is not a fan-out.
        let r = clean("flowchart LR\n  A[Tom & Jerry] --> B\n");
        assert_eq!((r.node_count, r.edge_count), (2, 1));
        // YAML front matter (`title`, `config`) before the header.
        let r = clean("---\ntitle: Orders\nconfig:\n  theme: dark\n---\nflowchart TD\n  A --> B\n");
        assert_eq!(r.kind, MermaidKind::Flowchart);
        // `%%{init}%%` directives and comments.
        clean("%%{init: {\"theme\": \"dark\"}}%%\nflowchart TD\n  %% a comment\n  A --> B\n");
        // Windows line endings.
        clean("sequenceDiagram\r\n  A->>B: hi\r\n");
    }

    #[test]
    fn front_matter_keeps_diagnostic_lines_and_streams() {
        let r =
            validate("---\ntitle: X\n---\nflowchar TD\n  A --> B\n", &CompileOptions::default());
        assert_eq!(r.diagnostics[0].code, codes::UNKNOWN_TYPE);
        assert_eq!(r.diagnostics[0].line, 4, "lines count from the top of the source");
        let opts = CompileOptions { streaming: true, ..CompileOptions::default() };
        // An unclosed front matter block is still arriving: nothing yet, no error.
        let r = validate("---\ntitle: X\n", &opts);
        assert!(!r.drawn && !r.has_errors(), "{:?}", r.diagnostics);
        let r = validate("---\ntitle: X\n---\nflowchart TD\n  A --> B\n  B -", &opts);
        assert!(r.drawn && !r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn closest_header_suggests_near_misses_only() {
        assert_eq!(closest_header("sequencediagram"), Some("sequenceDiagram"));
        assert_eq!(closest_header("flowhcart"), Some("flowchart"));
        assert_eq!(closest_header("banana"), None);
    }
}

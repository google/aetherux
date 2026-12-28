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

//! A lossless syntax tree for Dart expressions, statements, and files.
//!
//! [`DartCode`] is how the AST holds code below the widget level: an argument value, a
//! condition, a getter, a method body. It references a shared [`SourceFile`] and a byte range
//! within it, and exposes its [`Node`] tree whose every node carries its byte range in that
//! file. Rewrites ([`Edits`]) replace node ranges and leave everything else byte-for-byte as
//! written, so an untouched tree prints back unchanged.
//!
//! The tree models what the compiler reads (calls, members, closures, conditionals,
//! collection literals, blocks, and statements); anything else is a [`Kind::Group`] of its
//! parsed children or a [`Kind::Raw`] token, so every sub-expression is still reachable by a
//! walk.

mod parse;

use crate::diag::{DartDiagnosticSink, Span};
use crate::lexer::{Token, TokenKind};
use std::fmt;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

struct ParsedFile {
    root: Box<Node>,
    syntax_errors: Vec<(Range<usize>, &'static str, String)>,
}

/// A parsed Dart source buffer with optional byte-offset mapping back to the originally
/// authored source file (across class/overlay/l10n idiom rewrites).
pub struct SourceFile {
    src: String,
    authored_line_starts: Arc<Vec<usize>>,
    authored_len: usize,
    source_map: Option<Vec<u32>>,
    fixed_span: Option<Span>,
    parsed: OnceLock<ParsedFile>,
}

impl SourceFile {
    /// Creates a new `SourceFile` representing originally authored source text.
    pub fn new(src: impl Into<String>) -> Arc<Self> {
        let src = src.into();
        let authored_len = src.len();
        let authored_line_starts = Arc::new(compute_line_starts(&src));
        Arc::new(Self {
            src,
            authored_line_starts,
            authored_len,
            source_map: None,
            fixed_span: None,
            parsed: OnceLock::new(),
        })
    }

    /// Creates a `SourceFile` whose every span resolves to `span` (used when a widget idiom
    /// synthesizes replacement Dart text for a single widget call).
    pub fn with_fixed_span(src: impl Into<String>, span: Span) -> Arc<Self> {
        let src = src.into();
        let authored_len = src.len();
        let authored_line_starts = Arc::new(compute_line_starts(&src));
        Arc::new(Self {
            src,
            authored_line_starts,
            authored_len,
            source_map: None,
            fixed_span: Some(span),
            parsed: OnceLock::new(),
        })
    }

    pub fn as_str(&self) -> &str {
        &self.src
    }

    pub fn text(&self, range: &Range<usize>) -> &str {
        self.src.get(range.clone()).unwrap_or("")
    }

    fn ensure_parsed(&self) -> &ParsedFile {
        self.parsed.get_or_init(|| {
            let mut lex_sink = DartDiagnosticSink::new();
            let toks = crate::lexer::tokenize(&self.src, "<source>", &mut lex_sink);
            let mut syntax_errors = Vec::new();
            for d in lex_sink.diagnostics() {
                let start = d.span.offset.min(self.src.len());
                let end = (start + d.span.len.max(1)).min(self.src.len());
                syntax_errors.push((start..end, "AE2001", d.message.clone()));
            }
            if syntax_errors.is_empty() {
                check_balanced_delimiters(self, &toks, &mut syntax_errors);
            }
            let root = Box::new(parse::parse_tokens(&self.src, &toks, 0..self.src.len()));
            ParsedFile { root, syntax_errors }
        })
    }

    /// Root syntax node of this file.
    pub fn root(&self) -> &Node {
        &self.ensure_parsed().root
    }

    /// Emits any lexical or delimiter balance errors (`AE2001`) into `sink`.
    /// Returns `true` if any errors were reported.
    pub fn report_syntax_errors(&self, file_name: &str, sink: &mut DartDiagnosticSink) -> bool {
        let parsed = self.ensure_parsed();
        if parsed.syntax_errors.is_empty() {
            return false;
        }
        for (range, code, msg) in &parsed.syntax_errors {
            sink.error(code, file_name, self.span(range), msg.clone());
        }
        true
    }

    /// Resolves a byte `range` in `self.src` back to a 1-based [`Span`] in the originally
    /// authored source file.
    pub fn span(&self, range: &Range<usize>) -> Span {
        if let Some(fixed) = self.fixed_span {
            return fixed;
        }
        let orig_start = self.map_offset(range.start);
        let orig_end = if range.end > range.start {
            self.map_offset(range.end.saturating_sub(1)).saturating_add(1)
        } else {
            orig_start
        };
        let offset = orig_start.min(self.authored_len);
        let len = orig_end.saturating_sub(orig_start).max(1);
        let line_idx = match self.authored_line_starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let line = line_idx + 1;
        let col = offset.saturating_sub(self.authored_line_starts[line_idx]) + 1;
        Span::new(line, col, offset, len)
    }

    fn map_offset(&self, offset: usize) -> usize {
        match &self.source_map {
            Some(map) if !map.is_empty() => {
                let idx = offset.min(map.len() - 1);
                map[idx] as usize
            }
            _ => offset,
        }
    }

    /// Produces a rewritten `SourceFile` when a whole-file idiom pass transforms `self.src`
    /// into `new_src`, preserving byte-offset mapping back to the originally authored file.
    pub fn rewrite(self: &Arc<Self>, new_src: String) -> Arc<Self> {
        if new_src == self.src {
            return Arc::clone(self);
        }
        if let Some(fixed) = self.fixed_span {
            return Self::with_fixed_span(new_src, fixed);
        }
        let new_map =
            project_slice_source_map(self.src.as_bytes(), 0, new_src.as_bytes(), &self.source_map);
        Arc::new(Self {
            src: new_src,
            authored_line_starts: Arc::clone(&self.authored_line_starts),
            authored_len: self.authored_len,
            source_map: Some(new_map),
            fixed_span: None,
            parsed: OnceLock::new(),
        })
    }

    /// Produces a `SourceFile` for a rewritten slice `range` of `self`, mapping offsets in
    /// `new_slice` back to the authored coordinates of `range`.
    pub fn rewrite_slice(&self, range: &Range<usize>, new_slice: String) -> Arc<Self> {
        if let Some(fixed) = self.fixed_span {
            return Self::with_fixed_span(new_slice, fixed);
        }
        let old_slice = self.text(range).as_bytes();
        let new_map = project_slice_source_map(
            old_slice,
            range.start,
            new_slice.as_bytes(),
            &self.source_map,
        );
        Arc::new(Self {
            src: new_slice,
            authored_line_starts: Arc::clone(&self.authored_line_starts),
            authored_len: self.authored_len,
            source_map: Some(new_map),
            fixed_span: None,
            parsed: OnceLock::new(),
        })
    }
}

fn compute_line_starts(src: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    for (i, b) in src.bytes().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    starts
}

fn check_balanced_delimiters(
    file: &SourceFile,
    tokens: &[Token],
    errors: &mut Vec<(Range<usize>, &'static str, String)>,
) {
    let mut stack: Vec<(char, Range<usize>)> = Vec::new();
    let format_unmatched = |close_ch: char, stack: &[(char, Range<usize>)]| -> String {
        if let Some((open_ch, open_range)) = stack.last() {
            let open_span = file.span(open_range);
            format!(
                "Unmatched closing '{close_ch}' in Dart file (unclosed '{open_ch}' opened at line {}, column {})",
                open_span.line, open_span.col
            )
        } else {
            format!("Unmatched closing '{close_ch}' in Dart file")
        }
    };
    for tok in tokens {
        let range = tok.span.offset..tok.span.offset + tok.span.len.max(1);
        match tok.kind {
            TokenKind::LParen => stack.push(('(', range)),
            TokenKind::LBrace => stack.push(('{', range)),
            TokenKind::LBracket => stack.push(('[', range)),
            TokenKind::RParen => {
                if stack.last().map(|(c, _)| *c) == Some('(') {
                    stack.pop();
                } else {
                    errors.push((range, "AE2001", format_unmatched(')', &stack)));
                    return;
                }
            }
            TokenKind::RBrace => {
                if stack.last().map(|(c, _)| *c) == Some('{') {
                    stack.pop();
                } else {
                    errors.push((range, "AE2001", format_unmatched('}', &stack)));
                    return;
                }
            }
            TokenKind::RBracket => {
                if stack.last().map(|(c, _)| *c) == Some('[') {
                    stack.pop();
                } else {
                    errors.push((range, "AE2001", format_unmatched(']', &stack)));
                    return;
                }
            }
            _ => {}
        }
    }
    if let Some((open_ch, range)) = stack.pop() {
        let open_span = file.span(&range);
        errors.push((
            range,
            "AE2001",
            format!(
                "Unclosed delimiter '{open_ch}' in Dart source (opened at line {}, column {})",
                open_span.line, open_span.col
            ),
        ));
    }
}

/// Recovers missing closing `)` immediately before `; }` at the end of a deeply nested widget
/// return statement when inserting those closing parentheses produces a completely balanced file.
pub fn recover_missing_closing_parens(src: &str) -> Option<String> {
    let mut lex_sink = DartDiagnosticSink::new();
    let tokens = crate::lexer::tokenize(src, "<source>", &mut lex_sink);
    if !lex_sink.diagnostics().is_empty() {
        return None;
    }
    let mut stack: Vec<char> = Vec::new();
    let mut insertions: Vec<(usize, usize)> = Vec::new();
    for (idx, tok) in tokens.iter().enumerate() {
        match tok.kind {
            TokenKind::LParen => stack.push('('),
            TokenKind::LBrace => stack.push('{'),
            TokenKind::LBracket => stack.push('['),
            TokenKind::RParen => {
                if stack.last() == Some(&'(') {
                    stack.pop();
                } else {
                    return None;
                }
            }
            TokenKind::RBracket => {
                if stack.last() == Some(&'[') {
                    stack.pop();
                } else {
                    return None;
                }
            }
            TokenKind::RBrace => {
                if stack.last() == Some(&'{') {
                    stack.pop();
                } else if idx >= 2
                    && tokens[idx - 1].kind == TokenKind::Semicolon
                    && tokens[idx - 2].kind == TokenKind::RParen
                {
                    let k = stack.iter().rev().take_while(|&&c| c == '(').count();
                    if (1..=4).contains(&k) && stack.len() > k && stack[stack.len() - 1 - k] == '{'
                    {
                        insertions.push((tokens[idx - 1].span.offset, k));
                        stack.truncate(stack.len() - k - 1);
                    } else {
                        return None;
                    }
                } else {
                    return None;
                }
            }
            _ => {}
        }
    }
    if !stack.is_empty() || insertions.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(src.len() + insertions.len() * 2);
    let mut prev = 0usize;
    for (offset, count) in insertions {
        if offset < prev || offset > src.len() {
            return None;
        }
        out.push_str(&src[prev..offset]);
        for _ in 0..count {
            out.push(')');
        }
        prev = offset;
    }
    out.push_str(&src[prev..]);
    Some(out)
}

fn project_slice_source_map(
    old: &[u8],
    base_offset: usize,
    new: &[u8],
    old_map: &Option<Vec<u32>>,
) -> Vec<u32> {
    let old_at = |i: usize| -> u32 {
        let file_idx =
            if old.is_empty() { base_offset } else { base_offset + i.min(old.len() - 1) };
        match old_map {
            Some(m) if !m.is_empty() => m[file_idx.min(m.len() - 1)],
            _ => file_idx as u32,
        }
    };
    if new.is_empty() {
        return vec![0];
    }
    let mut out = vec![u32::MAX; new.len()];
    let mut prefix = 0usize;
    while prefix < old.len() && prefix < new.len() && old[prefix] == new[prefix] {
        out[prefix] = old_at(prefix);
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < (old.len() - prefix)
        && suffix < (new.len() - prefix)
        && old[old.len() - 1 - suffix] == new[new.len() - 1 - suffix]
    {
        let old_idx = old.len() - 1 - suffix;
        let new_idx = new.len() - 1 - suffix;
        out[new_idx] = old_at(old_idx);
        suffix += 1;
    }
    let old_mid_end = old.len() - suffix;
    let new_mid_end = new.len() - suffix;
    if prefix < new_mid_end {
        let mut runs = RunFinder::new(old, prefix..old_mid_end, new, prefix..new_mid_end);
        map_middle(&mut runs, prefix..old_mid_end, prefix..new_mid_end, &old_at, &mut out);
        let fallback = old_at(prefix);
        let mut last = fallback;
        for slot in &mut out[prefix..new_mid_end] {
            if *slot == u32::MAX {
                *slot = last;
            } else {
                last = *slot;
            }
        }
    }
    out
}

/// The shortest unchanged run [`map_middle`] looks for.
const MIN_MATCH: usize = 8;

/// Finds where runs of `new` occur in `old`: an index of every `MIN_MATCH`-byte window of `old`,
/// plus the match found last on each diagonal, so overlapping matches are measured once.
/// Every position here is an offset into the whole `old` or `new`.
struct RunFinder<'a> {
    old: &'a [u8],
    new: &'a [u8],
    /// Start of the indexed part of `old`.
    base: usize,
    /// First indexed window per hash bucket, relative to `base` (`NONE` when empty).
    heads: Vec<u32>,
    /// Next window in the same bucket, in ascending order.
    next: Vec<u32>,
    /// `new` range of the last match measured on diagonal `old position - new position`.
    diagonals: Vec<(u32, u32)>,
    /// Start of the scanned part of `new`.
    new_base: usize,
    /// For each position from `new_base` on, an upper bound for the end of any run starting
    /// there: every `MIN_MATCH`-byte window up to that end occurs somewhere in `old`.
    run_ends: Vec<u32>,
}

impl<'a> RunFinder<'a> {
    const NONE: u32 = u32::MAX;

    /// Indexes the windows of `old` inside `old_r`, to look for runs of `new` inside `new_r`.
    fn new(old: &'a [u8], old_r: Range<usize>, new: &'a [u8], new_r: Range<usize>) -> Self {
        let windows = (old_r.len() + 1).saturating_sub(MIN_MATCH);
        let mut finder = Self {
            old,
            new,
            base: old_r.start,
            heads: vec![Self::NONE; windows.next_power_of_two()],
            next: vec![Self::NONE; windows],
            diagonals: vec![(0, 0); old.len() + new.len() + 1],
            new_base: new_r.start,
            run_ends: vec![0; new_r.len()],
        };
        // Back to front, so each bucket lists its windows in ascending order.
        for w in (0..windows).rev() {
            let bucket = finder.bucket(&old[finder.base + w..]);
            finder.next[w] = finder.heads[bucket];
            finder.heads[bucket] = w as u32;
        }
        let mut next_end = 0;
        for i in (new_r.start..(new_r.end + 1).saturating_sub(MIN_MATCH)).rev() {
            next_end = if finder.occurs(&new[i..i + MIN_MATCH]) {
                next_end.max((i + MIN_MATCH) as u32)
            } else {
                0
            };
            finder.run_ends[i - new_r.start] = next_end;
        }
        finder
    }

    fn bucket(&self, window: &[u8]) -> usize {
        let hash = window[..MIN_MATCH].iter().fold(0u64, |h, &b| (h << 8) | u64::from(b));
        let hash = hash.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        (hash >> 32) as usize & (self.heads.len() - 1)
    }

    fn occurs(&self, needle: &[u8]) -> bool {
        let mut window = self.heads[self.bucket(needle)];
        while window != Self::NONE {
            let o = self.base + window as usize;
            if &self.old[o..o + MIN_MATCH] == needle {
                return true;
            }
            window = self.next[window as usize];
        }
        false
    }

    /// Length of the common run starting at `old[o..]` and `new[n..]`.
    fn run_len(&mut self, o: usize, n: usize) -> usize {
        let diagonal = &mut self.diagonals[o + self.new.len() - n];
        if (diagonal.0 as usize..diagonal.1 as usize).contains(&n) {
            return diagonal.1 as usize - n;
        }
        let len = self.old[o..].iter().zip(&self.new[n..]).take_while(|(a, b)| a == b).count();
        *diagonal = (n as u32, (n + len) as u32);
        len
    }

    /// The longest run of at least `MIN_MATCH` bytes shared by `old_r` and `new_r`, as
    /// `(old start, new start, length)`.
    fn longest_run(
        &mut self,
        old_r: &Range<usize>,
        new_r: &Range<usize>,
    ) -> Option<(usize, usize, usize)> {
        let mut best: Option<(usize, usize, usize)> = None;
        let mut best_len = 0usize;
        let mut i = new_r.start;
        // A run starting at `i` cannot be longer than what is left of `new_r`.
        while i + MIN_MATCH <= new_r.end && new_r.end - i > best_len {
            let run_end = self.run_ends[i - self.new_base] as usize;
            if run_end.saturating_sub(i) > best_len {
                let needle = &self.new[i..i + MIN_MATCH];
                let mut search = old_r.start;
                let mut window = self.heads[self.bucket(needle)];
                while window != Self::NONE {
                    let o = self.base + window as usize;
                    if o + MIN_MATCH > old_r.end {
                        break;
                    }
                    window = self.next[window as usize];
                    if o < search || &self.old[o..o + MIN_MATCH] != needle {
                        continue;
                    }
                    let len = self.run_len(o, i).min(old_r.end - o).min(new_r.end - i);
                    if len > best_len {
                        best_len = len;
                        best = Some((o, i, len));
                    }
                    search = o + len;
                }
            }
            i += if best_len >= 32 { 4 } else { 1 };
        }
        best
    }
}

fn map_middle(
    runs: &mut RunFinder<'_>,
    old_r: Range<usize>,
    new_r: Range<usize>,
    old_at: &dyn Fn(usize) -> u32,
    out: &mut [u32],
) {
    if old_r.len() < MIN_MATCH || new_r.len() < MIN_MATCH {
        return;
    }
    let Some((best_old, best_new, best_len)) = runs.longest_run(&old_r, &new_r) else {
        return;
    };
    for k in 0..best_len {
        out[best_new + k] = old_at(best_old + k);
    }
    if best_new > new_r.start && best_old > old_r.start {
        map_middle(runs, old_r.start..best_old, new_r.start..best_new, old_at, out);
    }
    let old_after = best_old + best_len;
    let new_after = best_new + best_len;
    if new_after < new_r.end && old_after < old_r.end {
        map_middle(runs, old_after..old_r.end, new_after..new_r.end, old_at, out);
    }
}

fn trim_range_in(src: &str, range: Range<usize>) -> Range<usize> {
    let end = range.end.min(src.len());
    let start = range.start.min(end);
    let slice = &src[start..end];
    let trimmed = slice.trim();
    if trimmed.is_empty() {
        return start..start;
    }
    let lead = trimmed.as_ptr() as usize - slice.as_ptr() as usize;
    let new_start = start + lead;
    new_start..(new_start + trimmed.len())
}

/// Code as written, backed by a shared [`SourceFile`] and a byte `range` within it.
#[derive(Clone)]
pub struct DartCode {
    file: Arc<SourceFile>,
    range: Range<usize>,
    /// Populated only when `range` does not match an exact node in `file.root()`.
    fallback: OnceLock<Box<Node>>,
}

impl Default for DartCode {
    fn default() -> Self {
        Self::new(String::new())
    }
}

impl DartCode {
    /// Code exactly as given.
    pub fn new(src: impl Into<String>) -> Self {
        Self::from_file(SourceFile::new(src))
    }

    /// Code covering all of `file`.
    pub fn from_file(file: Arc<SourceFile>) -> Self {
        let len = file.src.len();
        Self { file, range: 0..len, fallback: OnceLock::new() }
    }

    /// Zero-copy slice of `file` covering `range` (trimmed of outer whitespace).
    pub fn from_range(file: Arc<SourceFile>, range: Range<usize>) -> Self {
        let range = trim_range_in(&file.src, range);
        Self { file, range, fallback: OnceLock::new() }
    }

    /// Code as written by the author: the expression idioms (`idioms::exprs`) are lowered on
    /// the tree before it is stored.
    pub fn authored(src: impl Into<String>) -> Self {
        Self::new(src).into_authored()
    }

    /// Zero-copy slice of `file` covering `range`, with expression idioms lowered if any
    /// trigger matches.
    pub fn authored_from_range(file: &Arc<SourceFile>, range: Range<usize>) -> Self {
        Self::from_range(Arc::clone(file), range).into_authored()
    }

    /// Lowers expression idioms on `self` if any trigger matches; returns `self` unchanged
    /// (with zero copy and zero re-parse) in the common case where none apply.
    pub fn into_authored(self) -> Self {
        match crate::idioms::exprs::lower(&self) {
            Some(lowered) => Self::from_file(self.file.rewrite_slice(&self.range, lowered)),
            None => self,
        }
    }

    pub fn file(&self) -> &Arc<SourceFile> {
        &self.file
    }

    pub fn source(&self) -> &SourceFile {
        &self.file
    }

    pub fn range(&self) -> &Range<usize> {
        &self.range
    }

    /// Authored source [`Span`] of this code slice.
    pub fn span(&self) -> Span {
        self.file.span(&self.range)
    }

    /// Authored source [`Span`] of `node` within this `DartCode`.
    pub fn node_span(&self, node: &Node) -> Span {
        self.file.span(&node.range)
    }

    /// Authored source [`Span`] of `range` within this `DartCode`.
    pub fn range_span(&self, range: &Range<usize>) -> Span {
        self.file.span(range)
    }

    /// Zero-copy sub-`DartCode` for `node` sharing the same [`SourceFile`].
    pub fn sub(&self, node: &Node) -> Self {
        Self::from_range(Arc::clone(&self.file), node.range.clone())
    }

    /// Alias for [`Self::sub`].
    pub fn slice(&self, node: &Node) -> Self {
        self.sub(node)
    }

    /// Zero-copy sub-`DartCode` for `range` sharing the same [`SourceFile`].
    pub fn sub_range(&self, range: Range<usize>) -> Self {
        Self::from_range(Arc::clone(&self.file), range)
    }

    pub fn as_str(&self) -> &str {
        self.file.src.get(self.range.clone()).unwrap_or("")
    }

    pub fn into_string(self) -> String {
        self.as_str().to_string()
    }

    /// The syntax tree node of this code.
    pub fn tree(&self) -> &Node {
        if self.range.start == 0 && self.range.end == self.file.src.len() {
            return self.file.root();
        }
        if let Some(found) = self.file.root().find_node_at_range(&self.range) {
            return found;
        }
        self.fallback
            .get_or_init(|| Box::new(parse::parse_range(&self.file.src, self.range.clone())))
    }

    /// The single expression node represented by this `DartCode` (unwrapping a top-level
    /// `Kind::Group { tag: "code", children: [one] }` wrapper if present).
    pub fn expr(&self) -> &Node {
        let t = self.tree();
        match &t.kind {
            Kind::Group { tag: "code", children } if children.len() == 1 => &children[0],
            _ => t,
        }
    }

    /// Source of `range` (where `range` is a node/token range in `self.file`).
    pub fn text(&self, range: &Range<usize>) -> &str {
        self.file.src.get(range.clone()).unwrap_or("")
    }

    /// Applies `edits` (whose ranges are in `self.file` coordinates) to this `DartCode`'s
    /// slice text.
    pub fn apply(&self, edits: Edits) -> Option<String> {
        edits.apply_in(self.as_str(), self.range.start)
    }

    pub fn is_empty(&self) -> bool {
        self.as_str().is_empty()
    }

    pub fn is_true(&self) -> bool {
        self.expr().is_lit(&self.file, "true")
    }

    pub fn is_false(&self) -> bool {
        self.expr().is_lit(&self.file, "false")
    }

    pub fn is_null(&self) -> bool {
        self.expr().is_lit(&self.file, "null")
    }
}

impl AsRef<str> for DartCode {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Debug for DartCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl fmt::Display for DartCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl PartialEq for DartCode {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for DartCode {}

impl PartialEq<str> for DartCode {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for DartCode {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<String> for DartCode {
    fn eq(&self, other: &String) -> bool {
        self.as_str() == other.as_str()
    }
}

impl From<String> for DartCode {
    fn from(src: String) -> Self {
        Self::new(src)
    }
}

impl From<&str> for DartCode {
    fn from(src: &str) -> Self {
        Self::new(src)
    }
}

impl From<&String> for DartCode {
    fn from(src: &String) -> Self {
        Self::new(src.as_str())
    }
}

impl From<DartCode> for String {
    fn from(code: DartCode) -> Self {
        code.into_string()
    }
}

/// One node of the tree: its byte range in the [`DartCode`] and what it is.
#[derive(Clone, Debug)]
pub struct Node {
    pub range: Range<usize>,
    pub kind: Kind,
}

/// One segment of a Dart string literal ([`Kind::Str`]).
#[derive(Clone, Debug)]
pub enum StrPart {
    /// Raw literal characters inside the string quotes (with raw-string `\` and `$` normalized).
    Text(String),
    /// An interpolated `$ident` or `${expr}` node whose byte range is in [`SourceFile`]
    /// coordinates.
    Expr(Node),
}

#[derive(Clone, Debug)]
pub enum Kind {
    /// `name`, `this`, `context`.
    Ident(String),
    /// A string literal (adjacent literals joined): the decoded lexer value and its parsed parts.
    Str(String, Vec<StrPart>),
    /// A number, `true`, `false`, or `null`.
    Lit,
    /// `callee(args)`; a named argument is a [`Kind::Named`].
    Call { callee: Box<Node>, args: Vec<Node> },
    /// `name: value` (a named argument or a map entry with an identifier key).
    Named { name: String, value: Box<Node> },
    /// `target.name` / `target?.name`.
    Member { target: Box<Node>, name: String, null_safe: bool },
    /// `(params) => expr` / `(params) { ... }`: the body is a [`Kind::Block`] for the latter.
    Closure { params: Range<usize>, body: Box<Node> },
    /// `cond ? then : els`.
    Ternary { cond: Box<Node>, then: Box<Node>, els: Box<Node> },
    /// `[a, b]` (with any `const` / type arguments in the range).
    List(Vec<Node>),
    /// `const x`, `new x`, `await x`, `!x`, `-x`, `throw x`, `...x`.
    Prefix { op: String, operand: Box<Node> },
    /// `{ statements }`.
    Block(Vec<Node>),
    /// `@Name` / `@Name(args)`.
    Annotation { name: String, args: Vec<Node> },
    /// `final x = e, y;` / `String s = '';` (a local or a field): its [`Kind::Variable`]s.
    VarDecl(Vec<Node>),
    /// One variable of a [`Kind::VarDecl`].
    Variable { name: String, name_range: Range<usize>, init: Option<Box<Node>> },
    /// A function, method, or getter: `Type name(params) body` / `Type get name => e;`.
    Function { name: String, params: Range<usize>, body: Box<Node>, getter: bool },
    /// `class Name ... { members }` (or a mixin, extension, or enum); `body` is a [`Kind::Block`].
    Class { name: String, body: Box<Node> },
    /// Anything else the parser understands well enough to reach its parts: binary
    /// operators, assignments, statements, map literals, cascades, ... `tag` names it.
    Group { tag: &'static str, children: Vec<Node> },
    /// A token the parser does not model.
    Raw,
}

impl Node {
    /// The direct children, in source order.
    pub fn children(&self) -> Vec<&Node> {
        match &self.kind {
            Kind::Ident(_) | Kind::Lit | Kind::Raw => Vec::new(),
            Kind::Str(_, parts) => parts
                .iter()
                .filter_map(|p| match p {
                    StrPart::Expr(n) => Some(n),
                    StrPart::Text(_) => None,
                })
                .collect(),
            Kind::Call { callee, args } => {
                let mut v = vec![callee.as_ref()];
                v.extend(args.iter());
                v
            }
            Kind::Named { value, .. } => vec![value],
            Kind::Member { target, .. } => vec![target],
            Kind::Closure { body, .. } => vec![body],
            Kind::Ternary { cond, then, els } => vec![cond, then, els],
            Kind::List(items) | Kind::Block(items) => items.iter().collect(),
            Kind::Prefix { operand, .. } => vec![operand],
            Kind::Annotation { args, .. } | Kind::VarDecl(args) => args.iter().collect(),
            Kind::Variable { init, .. } => init.iter().map(|b| b.as_ref()).collect(),
            Kind::Function { body, .. } | Kind::Class { body, .. } => vec![body],
            Kind::Group { children, .. } => children.iter().collect(),
        }
    }

    /// Calls `f` on this node and every descendant, outermost first.
    pub fn walk<'a>(&'a self, f: &mut dyn FnMut(&'a Node)) {
        f(self);
        for c in self.children() {
            c.walk(f);
        }
    }

    pub fn ident(&self) -> Option<&str> {
        match &self.kind {
            Kind::Ident(s) => Some(s),
            _ => None,
        }
    }

    /// Whether this node (unwrapping outer parentheses and `const`) is a [`Kind::Lit`] whose
    /// trimmed text in `file` equals `s`.
    pub fn is_lit(&self, file: &SourceFile, s: &str) -> bool {
        let mut cur = self;
        loop {
            match &cur.kind {
                Kind::Group { tag: "paren" | "code", children } if children.len() == 1 => {
                    cur = &children[0];
                }
                Kind::Prefix { op, operand } if op == "const" || op == "new" => {
                    cur = operand;
                }
                _ => break,
            }
        }
        matches!(cur.kind, Kind::Lit) && file.text(&cur.range).trim() == s
    }

    /// Decoded string value of a [`Kind::Str`] literal.
    pub fn unquoted_str(&self) -> Option<&str> {
        match &self.kind {
            Kind::Str(s, _) => Some(s.as_str()),
            _ => None,
        }
    }

    /// `(target, name)` of a [`Kind::Member`] expression.
    pub fn member(&self) -> Option<(&Node, &str)> {
        match &self.kind {
            Kind::Member { target, name, .. } => Some((target.as_ref(), name.as_str())),
            _ => None,
        }
    }

    /// `Target.name` with an identifier target: `("Target", "name")`.
    pub fn qualified(&self) -> Option<(&str, &str)> {
        match &self.kind {
            Kind::Member { target, name, null_safe: false } => Some((target.ident()?, name)),
            _ => None,
        }
    }

    /// The node under a `const` / `new` prefix.
    pub fn without_const(&self) -> &Node {
        match &self.kind {
            Kind::Prefix { op, operand } if op == "const" || op == "new" => operand,
            _ => self,
        }
    }

    /// The node under an `await` prefix.
    pub fn without_await(&self) -> &Node {
        match &self.kind {
            Kind::Prefix { op, operand } if op == "await" => operand,
            _ => self,
        }
    }

    /// `(name, value)` of a [`Kind::Named`] argument.
    pub fn named(&self) -> Option<(&str, &Node)> {
        match &self.kind {
            Kind::Named { name, value } => Some((name.as_str(), value.as_ref())),
            _ => None,
        }
    }

    /// `(callee, args)` of a call.
    pub fn call(&self) -> Option<(&Node, &[Node])> {
        match &self.kind {
            Kind::Call { callee, args } => Some((callee, args)),
            _ => None,
        }
    }

    /// Callee identifier of a call (`Foo(...)` -> `Some("Foo")`).
    pub fn call_ident(&self) -> Option<&str> {
        self.call().and_then(|(c, _)| c.ident())
    }

    fn child_containing(&self, target: &Range<usize>) -> Option<&Node> {
        let contains = |n: &Node| n.range.start <= target.start && target.end <= n.range.end;
        match &self.kind {
            Kind::Ident(_) | Kind::Lit | Kind::Raw => None,
            Kind::Str(_, parts) => parts.iter().find_map(|p| match p {
                StrPart::Expr(n) if contains(n) => Some(n),
                _ => None,
            }),
            Kind::Call { callee, args } => {
                if contains(callee) {
                    return Some(callee);
                }
                args.iter().find(|c| contains(c))
            }
            Kind::Named { value, .. } => contains(value).then_some(value.as_ref()),
            Kind::Member { target: t, .. } => contains(t).then_some(t.as_ref()),
            Kind::Closure { body, .. } | Kind::Function { body, .. } | Kind::Class { body, .. } => {
                contains(body).then_some(body.as_ref())
            }
            Kind::Ternary { cond, then, els } => {
                [cond.as_ref(), then.as_ref(), els.as_ref()].into_iter().find(|c| contains(c))
            }
            Kind::List(items)
            | Kind::Block(items)
            | Kind::Annotation { args: items, .. }
            | Kind::VarDecl(items)
            | Kind::Group { children: items, .. } => items.iter().find(|c| contains(c)),
            Kind::Prefix { operand, .. } => contains(operand).then_some(operand.as_ref()),
            Kind::Variable { init, .. } => init.as_deref().filter(|c| contains(c)),
        }
    }

    /// Finds the node in `self` whose `range` equals `target` in `O(depth)` time without
    /// heap allocation.
    pub fn find_node_at_range(&self, target: &Range<usize>) -> Option<&Node> {
        if target.start < self.range.start || target.end > self.range.end {
            return None;
        }
        let mut cur = self;
        loop {
            if cur.range == *target && !matches!(cur.kind, Kind::Group { tag: "code", .. }) {
                return Some(cur);
            }
            match cur.child_containing(target) {
                Some(child) => cur = child,
                None => return (cur.range == *target).then_some(cur),
            }
        }
    }
}

/// The positional arguments of a call's argument list.
pub fn positional(args: &[Node]) -> Vec<&Node> {
    args.iter().filter(|a| !matches!(a.kind, Kind::Named { .. })).collect()
}

/// The value of the named argument `name`.
pub fn named<'a>(args: &'a [Node], name: &str) -> Option<&'a Node> {
    args.iter().find_map(|a| match &a.kind {
        Kind::Named { name: n, value } if n == name => Some(value.as_ref()),
        _ => None,
    })
}

/// Range replacements on a [`DartCode`]. Overlapping edits keep the first one pushed, so an
/// outer rewrite pushed before an inner one wins.
#[derive(Default)]
pub struct Edits(Vec<(Range<usize>, String)>);

impl Edits {
    pub fn replace(&mut self, range: Range<usize>, text: impl Into<String>) {
        if self.0.iter().any(|(r, _)| range.start < r.end && r.start < range.end) {
            return;
        }
        self.0.push((range, text.into()));
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The source with every edit applied; `None` when there are none.
    pub fn apply(self, src: &str) -> Option<String> {
        self.apply_in(src, 0)
    }

    /// Applies edits to `slice` whose starting byte offset in the file is `base_offset`.
    pub fn apply_in(mut self, slice: &str, base_offset: usize) -> Option<String> {
        if self.0.is_empty() {
            return None;
        }
        self.0.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
        let mut out = slice.to_string();
        for (r, t) in self.0 {
            let start = r.start.saturating_sub(base_offset);
            let end = r.end.saturating_sub(base_offset);
            if end <= out.len() && start <= end {
                out.replace_range(start..end, &t);
            }
        }
        (out != slice).then_some(out)
    }
}

#[cfg(test)]
mod tests;

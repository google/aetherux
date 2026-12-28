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

//! Zero-allocation compile-time node span table (`CompactSpanTable`).
//!
//! Records a fixed-size 16-byte [`CompactNodeSpan`] entry per sequential node ID
//! (`1..=N` in `Lowerer::assign_next_node_id`) into a pre-allocated `Vec` during
//! AST lowering, and lazily resolves `LineIndex` line/column/snippet and
//! component inlining call stacks only when a post-layout diagnostic (`AE6xxx`)
//! fires.

use aether_common::{ComponentCallSite, LineIndex, NodeSourceOrigin, SourceSpan};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Reserved flag on [`CompactNodeSpan::reserved`] indicating that a lowered
/// node had no mapped authored source span (`line = 0`).
pub const FLAG_UNMAPPED_SPAN: u16 = 1;

/// Sentinel on [`CompactInlineFrame::name_offset`] indicating that an inlined
/// call frame had no mapped authored source span (`line = 0`).
pub const UNMAPPED_NAME_OFFSET: u32 = u32::MAX;

/// Private Unicode noncharacter delimiters wrapping sideband authored source
/// marks (` \u{FDD0}line:col:offset\u{FDD1}`) injected during multi-dialect
/// `.pb` compilation and stripped prior to JSX parsing.
pub const SPAN_MARK_OPEN: char = '\u{FDD0}';
pub const SPAN_MARK_CLOSE: char = '\u{FDD1}';

/// Standard JSX opening element tag (`<Row ...>`, `<Text ...>`), whose tag name
/// is sliced from `&module.source[span_start..span_end]` on demand.
pub const TAG_KIND_ELEMENT: u16 = 0;
/// Literal JSX text node (`JSXChild::Text`).
pub const TAG_KIND_TEXT: u16 = 1;
/// Dynamic bound expression text node (`{expr}`).
pub const TAG_KIND_EXPR: u16 = 2;
/// Synthetic root or multi-child `Box` wrapper node.
pub const TAG_KIND_BOX_WRAPPER: u16 = 3;
/// Runtime repeater node (`.map(...)` -> `NodeType::Each`).
pub const TAG_KIND_EACH: u16 = 4;
/// `<Suspense fallback={...}>` fallback wrapper node.
pub const TAG_KIND_FALLBACK: u16 = 5;

/// Fixed-size 16-byte POD record indexed by the 1-based sequential node counter
/// (`node_ids` in `Lowerer::assign_next_node_id`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CompactNodeSpan {
    /// Index into `ModuleGraph::modules` (`0` = route file).
    pub module_id: u16,
    /// `0` = root screen component; `1..=K` = 1-based index into
    /// [`CompactSpanTable::frames`].
    pub inline_frame: u16,
    /// Tag kind (`TAG_KIND_*`) for recovering the tag name without string
    /// allocation during lowering.
    pub tag_kind: u16,
    /// Reserved padding for 4-byte alignment.
    pub reserved: u16,
    /// Byte offset (`oxc_span::Span::start`) in `modules[module_id]`.
    pub span_start: u32,
    /// Byte offset (`oxc_span::Span::end`) in `modules[module_id]`.
    pub span_end: u32,
}

/// Fixed-size 16-byte POD record for one component inlining call site
/// (`<MetricCard ... />`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CompactInlineFrame {
    /// `0` = called from root screen component; `1..=K` = enclosing inline frame.
    pub parent_frame: u16,
    /// Module where the `<Component ... />` call site was written.
    pub caller_module_id: u16,
    /// Byte offset of the `<Component ... />` opening tag in `caller_module_id`.
    pub call_span_start: u32,
    /// Byte end offset of the `<Component ... />` opening tag in `caller_module_id`.
    pub call_span_end: u32,
    /// Byte offset of the component identifier inside the opening tag.
    pub name_offset: u32,
}

/// Source path and text for one module in the compiled module graph, retained
/// only when `compile_screen` is called (`keep_module_sources = true`).
#[derive(Clone, Debug, Default)]
pub struct ModuleSourceEntry {
    pub file_path: String,
    pub source: String,
}

/// Compact side-table mapping emitted `UINode`s back to their TSX source
/// locations and component inlining call stacks.
#[derive(Clone, Debug, Default)]
pub struct CompactSpanTable {
    /// `UIScreen.screen_id` bytes used by `aether_common::base62::node_id_seq`.
    pub screen_id: Vec<u8>,
    /// Indexed by `(seq - 1)` where `seq` is the 1-based counter from
    /// `assign_next_node_id`. Pre-allocated with `Vec::with_capacity(256)`.
    pub nodes: Vec<CompactNodeSpan>,
    /// One entry per inlined component call site (`<MetricCard />`), typically
    /// 0–32 entries per screen.
    pub frames: Vec<CompactInlineFrame>,
    /// Populated only for nodes that override their auto ID via an explicit
    /// `id="my-btn"` attribute (`(explicit_id, 1-based seq)`).
    pub explicit_ids: Vec<(String, u32)>,
    /// Module paths and source texts, populated after lowering only when
    /// `compile_screen` is called (`keep_module_sources = true`).
    pub modules: Vec<ModuleSourceEntry>,
}

impl CompactSpanTable {
    /// Creates a pre-allocated table for a single route compilation.
    #[inline]
    pub fn with_capacity(node_capacity: usize) -> Self {
        Self {
            screen_id: Vec::new(),
            nodes: Vec::with_capacity(node_capacity),
            frames: Vec::with_capacity(16),
            explicit_ids: Vec::new(),
            modules: Vec::new(),
        }
    }

    /// Sets the `UIScreen.screen_id` bytes used to match auto-generated `n_xxxxxx` node IDs.
    #[inline]
    pub fn set_screen_id(&mut self, screen_id: &[u8]) {
        self.screen_id.clear();
        self.screen_id.extend_from_slice(screen_id);
    }

    /// Records the next sequential node (`seq = self.nodes.len() + 1`) in O(1)
    /// time with zero heap allocations on the pre-allocated vector.
    #[inline(always)]
    pub fn record_node(
        &mut self,
        module_id: u16,
        inline_frame: u16,
        tag_kind: u16,
        span_start: u32,
        span_end: u32,
    ) {
        self.nodes.push(CompactNodeSpan {
            module_id,
            inline_frame,
            tag_kind,
            reserved: 0,
            span_start,
            span_end,
        });
    }

    /// Pushes a component inlining call frame and returns its 1-based frame ID
    /// (`1..=K`, or `parent_frame` if `u16::MAX` frames are exceeded).
    #[inline]
    pub fn push_inline_frame(
        &mut self,
        parent_frame: u16,
        caller_module_id: u16,
        call_span_start: u32,
        call_span_end: u32,
    ) -> u16 {
        if self.frames.len() >= (u16::MAX as usize) - 1 {
            return parent_frame;
        }
        self.frames.push(CompactInlineFrame {
            parent_frame,
            caller_module_id,
            call_span_start,
            call_span_end,
            name_offset: call_span_start.saturating_add(1),
        });
        self.frames.len() as u16
    }

    /// Records an author-supplied `id="..."` attribute for the most recently
    /// allocated 1-based node sequence number `seq`.
    #[inline]
    pub fn record_explicit_id(&mut self, id: &str, seq: usize) {
        if seq == 0 {
            return;
        }
        let seq_u32 = seq as u32;
        if let Some(pos) = self.explicit_ids.iter().rposition(|(_, s)| *s == seq_u32) {
            if id.is_empty() {
                self.explicit_ids.remove(pos);
            } else {
                self.explicit_ids[pos].0 = id.to_owned();
            }
            return;
        }
        if !id.is_empty() {
            self.explicit_ids.push((id.to_owned(), seq_u32));
        }
    }

    /// Resolves the 1-based sequential node index (`1..=nodes.len()`) for
    /// `node_id` (either an auto-generated `n_<6 base62 chars>` ID, a
    /// repeater-expanded `row_0:n_<6 base62 chars>` or `card__r0` ID, or an
    /// explicit `id="..."` attribute).
    pub fn lookup_seq(&self, node_id: &str) -> Option<usize> {
        let after_colon = node_id.rsplit(':').next().unwrap_or(node_id);
        let base_id = match after_colon.rfind("__r") {
            Some(pos)
                if !after_colon[pos + 3..].is_empty()
                    && after_colon[pos + 3..].bytes().all(|b| b.is_ascii_digit()) =>
            {
                &after_colon[..pos]
            }
            _ => after_colon,
        };
        if aether_common::base62::is_compiler_auto_id(base_id.as_bytes()) {
            let mut buf = [0u8; 8];
            for seq in 1..=self.nodes.len() {
                if aether_common::base62::node_id_seq(&self.screen_id, seq, &mut buf) == base_id {
                    return Some(seq);
                }
            }
        }
        self.explicit_ids
            .iter()
            .rev()
            .find(|(id, _)| id == base_id || id == node_id)
            .map(|(_, seq)| *seq as usize)
            .filter(|&seq| seq >= 1 && seq <= self.nodes.len())
    }

    /// Lazily resolves the full [`NodeSourceOrigin`] (file path, 1-based
    /// line/column/snippet, JSX tag name, and outermost-first component inlining
    /// call stack) for `node_id`.
    pub fn resolve_by_node_id(&self, node_id: &str) -> Option<NodeSourceOrigin> {
        let seq = self.lookup_seq(node_id)?;
        let entry = self.nodes.get(seq - 1)?;
        let module = self.modules.get(entry.module_id as usize)?;
        let start = entry.span_start as usize;
        let end = (entry.span_end as usize).max(start);
        let (span, tag_name) = if entry.reserved == FLAG_UNMAPPED_SPAN {
            (
                SourceSpan { line: 0, column: 0, offset: 0, length: 0, snippet: String::new() },
                extract_tag_name(&module.source, entry.tag_kind, start, end),
            )
        } else {
            (
                LineIndex::resolve_single_span(&module.source, start, end.saturating_sub(start)),
                extract_tag_name(&module.source, entry.tag_kind, start, end),
            )
        };

        let mut inline_call_stack = Vec::new();
        let mut frame_id = entry.inline_frame;
        let mut guard = 0usize;
        while frame_id > 0 && guard < 128 {
            guard += 1;
            let Some(frame) = self.frames.get((frame_id - 1) as usize) else {
                break;
            };
            if let Some(caller_mod) = self.modules.get(frame.caller_module_id as usize) {
                let f_start = frame.call_span_start as usize;
                let f_end = (frame.call_span_end as usize).max(f_start);
                let call_span = if frame.name_offset == UNMAPPED_NAME_OFFSET {
                    SourceSpan { line: 0, column: 0, offset: 0, length: 0, snippet: String::new() }
                } else {
                    LineIndex::resolve_single_span(
                        &caller_mod.source,
                        f_start,
                        f_end.saturating_sub(f_start),
                    )
                };
                let comp_name =
                    extract_tag_name(&caller_mod.source, TAG_KIND_ELEMENT, f_start, f_end);
                inline_call_stack.push(ComponentCallSite {
                    component_name: comp_name,
                    file_path: caller_mod.file_path.clone(),
                    span: call_span,
                });
            }
            frame_id = frame.parent_frame;
        }
        inline_call_stack.reverse();

        Some(NodeSourceOrigin {
            node_id: node_id.to_owned(),
            tag_name,
            file_path: module.file_path.clone(),
            span,
            inline_call_stack,
        })
    }

    /// Remaps virtual generated-TSX modules, node spans, and component call frames
    /// back to their authored source files (`.kt`, `.swift`, `.dart`) using the
    /// [`SpanMarkMap`] tables stripped before JSX compilation.
    pub fn remap_authored_modules(&mut self, origins: &[AuthoredModuleOrigin]) {
        if origins.is_empty() {
            return;
        }
        let find_origin = |mod_path: &str| -> Option<&AuthoredModuleOrigin> {
            let p = Path::new(mod_path);
            origins
                .iter()
                .find(|o| {
                    o.virtual_tsx_path == p || o.virtual_tsx_path.to_string_lossy() == mod_path
                })
                .or_else(|| {
                    let fname = p.file_name()?;
                    origins.iter().find(|o| o.virtual_tsx_path.file_name() == Some(fname))
                })
        };

        let mut mapped_modules: Vec<Option<(&AuthoredModuleOrigin, Vec<usize>)>> =
            Vec::with_capacity(self.modules.len());
        for m in &self.modules {
            if let Some(orig) = find_origin(&m.file_path) {
                let offsets = compute_line_offsets(&orig.authored_source);
                mapped_modules.push(Some((orig, offsets)));
            } else {
                mapped_modules.push(None);
            }
        }

        for node in &mut self.nodes {
            let Some(Some((orig, line_offsets))) = mapped_modules.get(node.module_id as usize)
            else {
                continue;
            };
            if let Some((start, end)) = orig.marks.resolve_authored_range(
                node.span_start,
                node.span_end,
                &orig.authored_source,
                line_offsets,
            ) {
                node.span_start = start;
                node.span_end = end;
                node.reserved = 0;
            } else {
                node.span_start = 0;
                node.span_end = 0;
                node.reserved = FLAG_UNMAPPED_SPAN;
            }
        }

        for frame in &mut self.frames {
            let m_idx = frame.caller_module_id as usize;
            let Some(Some((orig, line_offsets))) = mapped_modules.get(m_idx) else {
                continue;
            };
            let tsx_comp_name = extract_tag_name(
                &self.modules[m_idx].source,
                TAG_KIND_ELEMENT,
                frame.call_span_start as usize,
                frame.call_span_end as usize,
            );
            if let Some((start, end)) = orig.marks.resolve_authored_range(
                frame.call_span_start,
                frame.call_span_end,
                &orig.authored_source,
                line_offsets,
            ) {
                frame.call_span_start = start;
                frame.call_span_end = end;
                frame.name_offset = start;
            } else if let Some((start, end)) =
                find_ident_line_range(&orig.authored_source, &tsx_comp_name, line_offsets)
            {
                frame.call_span_start = start;
                frame.call_span_end = end;
                frame.name_offset = start;
            } else {
                frame.call_span_start = 0;
                frame.call_span_end = 0;
                frame.name_offset = UNMAPPED_NAME_OFFSET;
            }
        }

        for (m_idx, mapped) in mapped_modules.into_iter().enumerate() {
            if let Some((orig, _)) = mapped {
                self.modules[m_idx].file_path = orig.authored_path.clone();
                self.modules[m_idx].source = orig.authored_source.clone();
            }
        }
    }
}

thread_local! {
    static SPAN_MARKS_ENABLED: Cell<bool> = const { Cell::new(false) };
}

/// RAII scope enabling sideband authored-span markers during multi-dialect
/// lowering to virtual TSX (`compile_*_str_with_spans`), leaving `--emit-tsx`
/// transpilation untouched.
pub struct SpanMarkGuard {
    prev: bool,
}

impl SpanMarkGuard {
    #[inline]
    pub fn enable() -> Self {
        let prev = SPAN_MARKS_ENABLED.with(|c| {
            let old = c.get();
            c.set(true);
            old
        });
        Self { prev }
    }
}

impl Drop for SpanMarkGuard {
    #[inline]
    fn drop(&mut self) {
        SPAN_MARKS_ENABLED.with(|c| c.set(self.prev));
    }
}

/// Whether sideband span-marking is active on the current thread.
#[inline]
pub fn span_marks_enabled() -> bool {
    SPAN_MARKS_ENABLED.with(Cell::get)
}

/// Injects an authored `(line, col, offset)` mark onto every unmarked indented
/// JSX opening tag line in `lines` when [`SpanMarkGuard`] is active.
pub fn inject_span_marks_in_lines(lines: &mut [String], line: usize, col: usize, offset: usize) {
    if !span_marks_enabled() || line == 0 {
        return;
    }
    for s in lines.iter_mut() {
        inject_mark_on_single_line(s, line, col, offset);
    }
}

/// Injects an authored `(line, col, offset)` mark onto every unmarked indented
/// JSX opening tag line inside a multi-line TSX string when [`SpanMarkGuard`] is active.
pub fn inject_span_marks_in_str(tsx: &mut String, line: usize, col: usize, offset: usize) {
    if !span_marks_enabled() || line == 0 || !tsx.contains('<') {
        return;
    }
    let mut changed = false;
    let mut parts: Vec<String> = tsx.split('\n').map(String::from).collect();
    for part in &mut parts {
        if inject_mark_on_single_line(part, line, col, offset) {
            changed = true;
        }
    }
    if changed {
        *tsx = parts.join("\n");
    }
}

fn inject_mark_on_single_line(
    line_str: &mut String,
    line: usize,
    col: usize,
    offset: usize,
) -> bool {
    let trimmed = line_str.trim_start();
    let bytes = trimmed.as_bytes();
    if bytes.first() != Some(&b'<')
        || !bytes.get(1).is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
    {
        return false;
    }
    let indent_len = line_str.len() - trimmed.len();
    let after_lt = &trimmed[1..];
    let tag_len = after_lt
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(*b, b'_' | b'.' | b':' | b'-' | b'$'))
        .count();
    if tag_len == 0 {
        return false;
    }
    let after_tag = &after_lt[tag_len..];
    if after_tag.contains(SPAN_MARK_OPEN) {
        return false;
    }
    let insert_pos = indent_len + 1 + tag_len;
    let mark = format!(" {SPAN_MARK_OPEN}{line}:{col}:{offset}{SPAN_MARK_CLOSE}");
    line_str.insert_str(insert_pos, &mark);
    true
}

/// One stripped authored source location anchored to a clean TSX `<Tag` byte offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpanMark {
    pub tsx_tag_start: u32,
    pub line: u32,
    pub col: u32,
    pub offset: u32,
}

/// Sorted table of [`SpanMark`]s extracted from a lowered virtual TSX module.
#[derive(Clone, Debug, Default)]
pub struct SpanMarkMap {
    marks: Vec<SpanMark>,
}

/// Authored file path, source text, and stripped [`SpanMarkMap`] for one virtual TSX module.
#[derive(Clone, Debug)]
pub struct AuthoredModuleOrigin {
    pub virtual_tsx_path: PathBuf,
    pub authored_path: String,
    pub authored_source: String,
    pub marks: SpanMarkMap,
}

/// Strips all sideband ` \u{FDD0}line:col:offset\u{FDD1}` markers from `marked_tsx`,
/// returning the byte-clean TSX string alongside its sorted [`SpanMarkMap`].
pub fn strip_span_marks(marked_tsx: &str) -> (String, SpanMarkMap) {
    if !marked_tsx.contains(SPAN_MARK_OPEN) {
        return (marked_tsx.to_owned(), SpanMarkMap::default());
    }
    let mut clean = String::with_capacity(marked_tsx.len());
    let mut marks = Vec::new();
    let mut cursor = 0usize;
    let open_pat_len = 1 + SPAN_MARK_OPEN.len_utf8(); // leading space + '\u{FDD0}'
    let close_len = SPAN_MARK_CLOSE.len_utf8();

    while let Some(rel_open) = marked_tsx[cursor..].find(SPAN_MARK_OPEN) {
        let open_char_pos = cursor + rel_open;
        let has_leading_space =
            open_char_pos > cursor && marked_tsx.as_bytes()[open_char_pos - 1] == b' ';
        let copy_end = if has_leading_space { open_char_pos - 1 } else { open_char_pos };
        clean.push_str(&marked_tsx[cursor..copy_end]);

        let payload_start = open_char_pos + SPAN_MARK_OPEN.len_utf8();
        let Some(rel_close) = marked_tsx[payload_start..].find(SPAN_MARK_CLOSE) else {
            // Malformed unclosed marker: copy remainder verbatim.
            let _ = open_pat_len;
            clean.push_str(&marked_tsx[copy_end..]);
            cursor = marked_tsx.len();
            break;
        };
        let payload = &marked_tsx[payload_start..payload_start + rel_close];
        if let Some((line, col, offset)) = parse_mark_payload(payload) {
            let tag_start = find_preceding_lt_offset(&clean);
            marks.push(SpanMark { tsx_tag_start: tag_start as u32, line, col, offset });
        }
        cursor = payload_start + rel_close + close_len;
    }
    if cursor < marked_tsx.len() {
        clean.push_str(&marked_tsx[cursor..]);
    }
    marks.sort_by_key(|m| m.tsx_tag_start);
    marks.dedup_by_key(|m| m.tsx_tag_start);
    (clean, SpanMarkMap { marks })
}

fn parse_mark_payload(payload: &str) -> Option<(u32, u32, u32)> {
    let mut it = payload.split(':');
    let line: u32 = it.next()?.parse().ok()?;
    let col: u32 = it.next()?.parse().ok()?;
    let offset: u32 = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    (line > 0).then_some((line, col.max(1), offset))
}

fn find_preceding_lt_offset(clean_prefix: &str) -> usize {
    clean_prefix.rfind('<').unwrap_or(clean_prefix.len())
}

impl SpanMarkMap {
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.marks.is_empty()
    }

    /// Maps a TSX byte offset (such as a forwarded backend diagnostic's `span.offset`
    /// or `line`/`col`) to the nearest authored `(line, col, byte_offset, line_len)`.
    pub fn resolve_tsx_offset_in_authored(
        &self,
        tsx_offset: usize,
        authored_src: &str,
    ) -> Option<(usize, usize, usize, usize)> {
        let mark = self.lookup_mark(tsx_offset as u32, (tsx_offset as u32).saturating_add(1))?;
        let line_offsets = compute_line_offsets(authored_src);
        let (start, end) = mark_to_authored_range(mark, authored_src, &line_offsets)?;
        let line_idx = (mark.line as usize).saturating_sub(1);
        let line_start = line_offsets.get(line_idx).copied().unwrap_or(start as usize);
        let line_end = line_offsets
            .get(line_idx + 1)
            .map(|&n| n.saturating_sub(1))
            .unwrap_or(authored_src.len());
        Some((
            mark.line as usize,
            mark.col as usize,
            start as usize,
            line_end.saturating_sub(line_start).max(1).max((end - start) as usize),
        ))
    }

    fn lookup_mark(&self, tsx_start: u32, tsx_end: u32) -> Option<SpanMark> {
        if self.marks.is_empty() {
            return None;
        }
        match self.marks.binary_search_by_key(&tsx_start, |m| m.tsx_tag_start) {
            Ok(idx) => Some(self.marks[idx]),
            Err(idx) => {
                if let Some(m) = self.marks.get(idx) {
                    if m.tsx_tag_start < tsx_end {
                        return Some(*m);
                    }
                }
                if idx > 0 {
                    Some(self.marks[idx - 1])
                } else {
                    // Before the first marked tag (imports, helper preamble): no authored line.
                    None
                }
            }
        }
    }

    fn resolve_authored_range(
        &self,
        tsx_start: u32,
        tsx_end: u32,
        authored_src: &str,
        line_offsets: &[usize],
    ) -> Option<(u32, u32)> {
        let mark = self.lookup_mark(tsx_start, tsx_end)?;
        mark_to_authored_range(mark, authored_src, line_offsets)
    }
}

fn compute_line_offsets(src: &str) -> Vec<usize> {
    let mut offsets = vec![0usize];
    for (i, b) in src.bytes().enumerate() {
        if b == b'\n' {
            offsets.push(i + 1);
        }
    }
    offsets
}

fn snap_char_boundary(src: &str, mut pos: usize) -> usize {
    pos = pos.min(src.len());
    while pos > 0 && !src.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

fn mark_to_authored_range(
    mark: SpanMark,
    authored_src: &str,
    line_offsets: &[usize],
) -> Option<(u32, u32)> {
    if mark.line == 0 || line_offsets.is_empty() {
        return None;
    }
    let line_idx = (mark.line as usize).saturating_sub(1).min(line_offsets.len() - 1);
    let line_start = line_offsets[line_idx];
    let line_end = line_offsets
        .get(line_idx + 1)
        .map(|&n| n.saturating_sub(1))
        .unwrap_or(authored_src.len())
        .max(line_start);

    let start = if (mark.offset as usize) >= line_start && (mark.offset as usize) <= line_end {
        snap_char_boundary(authored_src, mark.offset as usize)
    } else {
        let line_slice = &authored_src[line_start..line_end];
        let char_off = line_slice
            .char_indices()
            .nth((mark.col as usize).saturating_sub(1))
            .map(|(i, _)| i)
            .unwrap_or(0);
        line_start + char_off
    };
    let end = snap_char_boundary(authored_src, line_end).max(start);
    Some((start as u32, end as u32))
}

fn find_ident_line_range(src: &str, ident: &str, line_offsets: &[usize]) -> Option<(u32, u32)> {
    if ident.is_empty() || ident == "Fragment" || ident == "Node" {
        return None;
    }
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let bytes = src.as_bytes();
    let mut from = 0usize;
    while let Some(rel) = src[from..].find(ident) {
        let at = from + rel;
        let end_ident = at + ident.len();
        let bounded = (at == 0 || !is_word(bytes[at - 1]))
            && (end_ident >= bytes.len() || !is_word(bytes[end_ident]));
        let followed_by_call = src[end_ident..].trim_start().starts_with(['(', '{']);
        if bounded && followed_by_call {
            let line_idx = match line_offsets.binary_search(&at) {
                Ok(i) => i,
                Err(i) => i.saturating_sub(1),
            };
            let line_end = line_offsets
                .get(line_idx + 1)
                .map(|&n| n.saturating_sub(1))
                .unwrap_or(src.len())
                .max(at);
            return Some((at as u32, line_end as u32));
        }
        from = end_ident;
    }
    None
}

fn extract_tag_name(source: &str, tag_kind: u16, start: usize, end: usize) -> String {
    match tag_kind {
        TAG_KIND_TEXT => return "#text".to_owned(),
        TAG_KIND_EXPR => return "{expression}".to_owned(),
        TAG_KIND_BOX_WRAPPER => return "Box".to_owned(),
        TAG_KIND_EACH => return "Each".to_owned(),
        TAG_KIND_FALLBACK => return "Fallback".to_owned(),
        _ => {}
    }
    let Some(slice) = source.get(start..end) else {
        return "Node".to_owned();
    };
    let trimmed = slice.trim_start();
    let is_jsx_tag = trimmed.starts_with('<');
    let mut after_lt = trimmed.strip_prefix('<').unwrap_or(trimmed).trim_start();
    if !is_jsx_tag {
        for kw in ["return ", "const ", "new "] {
            if let Some(rest) = after_lt.strip_prefix(kw) {
                after_lt = rest.trim_start();
            }
        }
        for recv in ["self.", "this."] {
            if let Some(rest) = after_lt.strip_prefix(recv) {
                after_lt = rest;
            }
        }
    }
    let name_len = after_lt
        .bytes()
        .take_while(|b| {
            b.is_ascii_alphanumeric()
                || if is_jsx_tag {
                    matches!(*b, b'_' | b'.' | b':' | b'-' | b'$')
                } else {
                    matches!(*b, b'_' | b'.' | b'$')
                }
        })
        .count();
    if name_len > 0 {
        after_lt[..name_len].trim_end_matches('.').to_owned()
    } else {
        "Fragment".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        compile_screen, CompileOptions, DiagnosticSink, MemoryFileResolver, Source, Trust,
    };
    use std::collections::HashMap;
    use std::path::Path;

    #[test]
    fn compact_node_span_is_16_bytes() {
        assert_eq!(std::mem::size_of::<CompactNodeSpan>(), 16);
        assert_eq!(std::mem::size_of::<CompactInlineFrame>(), 16);
    }

    #[test]
    fn span_table_resolves_inlined_component_and_explicit_ids() {
        let mut files = HashMap::new();
        files.insert(
            std::path::PathBuf::from("/src/Card.tsx"),
            "export function MetricCard({ label }: { label: string }) {\n  return (\n    <HStack className=\"p-8\">\n      <Button id=\"save-btn\"><Text>{label}</Text></Button>\n    </HStack>\n  );\n}\n"
                .to_owned(),
        );
        let app_src = "import { MetricCard } from './Card';\nexport default function App() {\n  return (\n    <VStack>\n      <MetricCard label=\"Save\" />\n    </VStack>\n  );\n}\n";
        let resolver = MemoryFileResolver::new(files);
        let opts = CompileOptions {
            trust: Trust::Trusted,
            resolve_dir: Some(Path::new("/src")),
            ..CompileOptions::default()
        };
        let mut sink = DiagnosticSink::new();
        let compiled = compile_screen(
            Source::Text { text: app_src, path: Path::new("/src/App.tsx") },
            &resolver,
            &opts,
            &mut sink,
        )
        .expect("screen compiles");

        let root_id = compiled.screen.root().id().to_str().unwrap();
        let root_origin = compiled.span_table.resolve_by_node_id(root_id).expect("root origin");
        assert_eq!(root_origin.tag_name, "VStack");
        assert_eq!(root_origin.file_path, "/src/App.tsx");
        assert_eq!(root_origin.span.line, 4);
        assert!(root_origin.inline_call_stack.is_empty());

        let row_node = compiled.screen.root().children().get(0).expect("row child");
        let row_id = row_node.id().to_str().unwrap();
        let row_origin = compiled.span_table.resolve_by_node_id(row_id).expect("row origin");
        assert_eq!(row_origin.tag_name, "HStack");
        assert_eq!(row_origin.file_path, "/src/Card.tsx");
        assert_eq!(row_origin.span.line, 3);
        assert_eq!(row_origin.inline_call_stack.len(), 1);
        assert_eq!(row_origin.inline_call_stack[0].component_name, "MetricCard");
        assert_eq!(row_origin.inline_call_stack[0].file_path, "/src/App.tsx");
        assert_eq!(row_origin.inline_call_stack[0].span.line, 5);

        let btn_origin =
            compiled.span_table.resolve_by_node_id("save-btn").expect("explicit id origin");
        assert_eq!(btn_origin.tag_name, "Button");
        assert_eq!(btn_origin.file_path, "/src/Card.tsx");
        assert_eq!(btn_origin.span.line, 4);
        assert_eq!(btn_origin.inline_call_stack.len(), 1);
        assert_eq!(btn_origin.inline_call_stack[0].component_name, "MetricCard");

        let repeater_clone_origin = compiled
            .span_table
            .resolve_by_node_id("row_0:save-btn__r3")
            .expect("repeater clone id origin");
        assert_eq!(repeater_clone_origin.tag_name, "Button");
        assert_eq!(repeater_clone_origin.file_path, "/src/Card.tsx");
        assert_eq!(repeater_clone_origin.span.line, 4);
    }

    #[test]
    fn span_table_resolves_passed_jsx_children_and_synthetic_root_box() {
        let mut files = HashMap::new();
        files.insert(
            std::path::PathBuf::from("/src/Shell.tsx"),
            "export function Shell({ children }: { children: any }) {\n  return <VStack>{children}</VStack>;\n}\n"
                .to_owned(),
        );
        let app_src = "import { Shell } from './Shell';\nexport default function App() {\n  return (\n    <>\n      <Shell>\n        <Text id=\"passed-child\">Hello</Text>\n      </Shell>\n      <Shell>\n        <Text id=\"second-child\">World</Text>\n      </Shell>\n    </>\n  );\n}\n";
        let resolver = MemoryFileResolver::new(files);
        let opts = CompileOptions {
            trust: Trust::Trusted,
            resolve_dir: Some(Path::new("/src")),
            ..CompileOptions::default()
        };
        let mut sink = DiagnosticSink::new();
        let compiled = compile_screen(
            Source::Text { text: app_src, path: Path::new("/src/App.tsx") },
            &resolver,
            &opts,
            &mut sink,
        )
        .expect("screen compiles");

        let root_id = compiled.screen.root().id().to_str().unwrap();
        let root_origin = compiled.span_table.resolve_by_node_id(root_id).expect("root box origin");
        assert_eq!(root_origin.tag_name, "Box");
        assert_eq!(root_origin.file_path, "/src/App.tsx");
        assert!(root_origin.inline_call_stack.is_empty());

        let child_origin =
            compiled.span_table.resolve_by_node_id("passed-child").expect("passed child origin");
        assert_eq!(child_origin.tag_name, "Text");
        assert_eq!(child_origin.file_path, "/src/App.tsx");
        assert_eq!(child_origin.span.line, 6);
        assert_eq!(child_origin.inline_call_stack.len(), 1);
        assert_eq!(child_origin.inline_call_stack[0].component_name, "Shell");
        assert_eq!(child_origin.inline_call_stack[0].file_path, "/src/App.tsx");
        assert_eq!(child_origin.inline_call_stack[0].span.line, 5);
    }

    #[test]
    fn span_marks_strip_byte_exact_and_remap_authored_modules_with_unicode() {
        let unmarked = "export default function App() {\n  return (\n    <VStack>\n      <Text id=\"greeting\">مرحبا こんにちは</Text>\n    </VStack>\n  );\n}\n";
        let dart_src = "import 'package:flutter/material.dart';\n\nclass App extends StatelessWidget {\n  @override\n  Widget build(BuildContext context) {\n    return Column(\n      children: [\n        const Text('مرحبا こんにちは'),\n      ],\n    );\n  }\n}\n";
        let col_offset = dart_src.find("Column(").unwrap();
        let txt_offset = dart_src.find("const Text(").unwrap();

        let marked = {
            let _guard = SpanMarkGuard::enable();
            let mut inner = vec!["      <Text id=\"greeting\">مرحبا こんにちは</Text>".to_owned()];
            inject_span_marks_in_lines(&mut inner, 8, 9, txt_offset);
            let mut outer = vec!["    <VStack>".to_owned()];
            outer.extend(inner);
            outer.push("    </VStack>".to_owned());
            inject_span_marks_in_lines(&mut outer, 6, 12, col_offset);
            format!(
                "export default function App() {{\n  return (\n{}\n  );\n}}\n",
                outer.join("\n")
            )
        };
        assert!(!span_marks_enabled());

        let (clean, marks) = strip_span_marks(&marked);
        assert_eq!(clean, unmarked, "stripping marks must yield byte-exact TSX");

        let resolver = MemoryFileResolver::new(HashMap::new());
        let mut sink = DiagnosticSink::new();
        let mut compiled = compile_screen(
            Source::Text { text: &clean, path: Path::new("/src/App.tsx") },
            &resolver,
            &CompileOptions::default(),
            &mut sink,
        )
        .expect("compiles");

        compiled.span_table.remap_authored_modules(&[AuthoredModuleOrigin {
            virtual_tsx_path: PathBuf::from("/src/App.tsx"),
            authored_path: "/src/App.dart".to_owned(),
            authored_source: dart_src.to_owned(),
            marks,
        }]);

        let root_id = compiled.screen.root().id().to_str().unwrap();
        let root_orig = compiled.span_table.resolve_by_node_id(root_id).expect("root");
        assert_eq!(root_orig.file_path, "/src/App.dart");
        assert_eq!(root_orig.tag_name, "Column");
        assert_eq!(root_orig.span.line, 6);
        assert!(root_orig.span.snippet.contains("return Column("));

        let txt_orig = compiled.span_table.resolve_by_node_id("greeting").expect("greeting");
        assert_eq!(txt_orig.file_path, "/src/App.dart");
        assert_eq!(txt_orig.tag_name, "Text");
        assert_eq!(txt_orig.span.line, 8);
        assert!(txt_orig.span.snippet.contains("const Text('مرحبا こんにちは')"));
    }
}

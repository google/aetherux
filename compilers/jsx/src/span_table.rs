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

use aether_common::{ComponentCallSite, LineIndex, NodeSourceOrigin};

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
        let span = LineIndex::new(&module.source).resolve_span(start, end.saturating_sub(start));
        let tag_name = extract_tag_name(&module.source, entry.tag_kind, start, end);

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
                let call_span = LineIndex::new(&caller_mod.source)
                    .resolve_span(f_start, f_end.saturating_sub(f_start));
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
    let after_lt = trimmed.strip_prefix('<').unwrap_or(trimmed).trim_start();
    let name_len = after_lt
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(*b, b'_' | b'.' | b':' | b'-' | b'$'))
        .count();
    if name_len > 0 {
        after_lt[..name_len].to_owned()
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
}

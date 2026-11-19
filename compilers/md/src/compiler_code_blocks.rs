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

//! Callouts, fence info, and Mermaid and code cards.

use super::*;

/// A GitHub Markdown alert marker, and the typed styling it lowers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalloutKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl CalloutKind {
    fn split_marker(text: &str) -> Option<(CalloutKind, Option<String>, &str)> {
        const MARKERS: &[(&str, &str, CalloutKind)] = &[
            ("[!NOTE]", "[!NOTE:", CalloutKind::Note),
            ("[!INFO]", "[!INFO:", CalloutKind::Note),
            ("[!TIP]", "[!TIP:", CalloutKind::Tip),
            ("[!IMPORTANT]", "[!IMPORTANT:", CalloutKind::Important),
            ("[!WARNING]", "[!WARNING:", CalloutKind::Warning),
            ("[!CAUTION]", "[!CAUTION:", CalloutKind::Caution),
            ("[!DANGER]", "[!DANGER:", CalloutKind::Caution),
        ];
        let trimmed = text.trim_start();
        for (marker, titled_prefix, kind) in MARKERS {
            if let Some(rest) = trimmed.strip_prefix(marker) {
                return Some((*kind, None, rest));
            }
            if let Some(after_prefix) = trimmed.strip_prefix(titled_prefix) {
                if let Some((custom_title, rest)) = after_prefix.split_once(']') {
                    let clean_title = custom_title.trim();
                    return Some((
                        *kind,
                        (!clean_title.is_empty()).then(|| clean_title.to_string()),
                        rest,
                    ));
                }
            }
        }
        None
    }

    pub(super) fn icon(self) -> &'static str {
        match self {
            CalloutKind::Note => "ℹ️",
            CalloutKind::Tip => "💡",
            CalloutKind::Important => "📌",
            CalloutKind::Warning => "⚠️",
            CalloutKind::Caution => "🚨",
        }
    }

    pub(super) fn badge(self) -> &'static str {
        match self {
            CalloutKind::Note => "ℹ️ Note",
            CalloutKind::Tip => "💡 Tip",
            CalloutKind::Important => "📌 Important",
            CalloutKind::Warning => "⚠️ Warning",
            CalloutKind::Caution => "🚨 Caution",
        }
    }

    pub(super) fn a11y_role(self) -> &'static str {
        match self {
            CalloutKind::Warning | CalloutKind::Caution => "alert",
            _ => "note",
        }
    }

    fn class_selector(self) -> &'static str {
        match self {
            CalloutKind::Note => "ae-callout-note",
            CalloutKind::Tip => "ae-callout-tip",
            CalloutKind::Important => "ae-callout-important",
            CalloutKind::Warning => "ae-callout-warning",
            CalloutKind::Caution => "ae-callout-caution",
        }
    }

    fn accent_token(self) -> &'static str {
        match self {
            CalloutKind::Note => "color-info",
            CalloutKind::Tip => "color-success",
            CalloutKind::Important => "color-primary",
            CalloutKind::Warning => "color-warning",
            CalloutKind::Caution => "color-error",
        }
    }

    fn surface_token(self) -> &'static str {
        match self {
            CalloutKind::Note => "color-info-subtle",
            CalloutKind::Tip => "color-success-subtle",
            CalloutKind::Important => "color-primary-subtle",
            CalloutKind::Warning => "color-warning-subtle",
            CalloutKind::Caution => "color-error-subtle",
        }
    }
}

/// Restyles a blockquote container in-place on its arena as a callout of the given kind.
pub(super) fn apply_callout_container_style_mut(node: &mut UINodeMut<'_>, kind: CalloutKind) {
    node.set_type(NodeType::Stack);
    node.set_tracking_type("Callout");
    {
        let mut ls = node.layout_style_mut();
        ls.set_direction(layout_rust_proto::StackDirection::Vertical);
        ls.set_gap(dp(SPACE_SM));
        set_insets_all(&mut ls.padding_mut(), SPACE_MD);
        set_radius_all(&mut ls.radius_mut(), SPACE_SM);
        ls.background_color_mut().set_token_key(kind.surface_token());
        set_rule(&mut ls.border_sides_mut().start_mut(), 3.0, kind.accent_token());
        ls.accent_color_mut().set_token_key(kind.accent_token());
    }
    node.set_a11y_role(kind.a11y_role());
    node.class_selectors_mut().push("ae-callout");
    node.class_selectors_mut().push(kind.class_selector());
}

/// Initializes the badge row a callout opens with in-place on the callout's arena.
pub(super) fn init_callout_header(
    header_row: &mut UINodeMut<'_>,
    node_id_seq: &mut NodeIdSeq<'_>,
    kind: CalloutKind,
    custom_title: Option<&str>,
) {
    next_md_id(node_id_seq, |hdr_id| {
        init_node(header_row, hdr_id, NodeType::Stack, &[]);
    });
    header_row.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
    header_row.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Center);
    header_row.layout_style_mut().set_gap(dp(SPACE_SM));

    let badge_text: Cow<'_, str> = match custom_title {
        Some(title) if !title.is_empty() => Cow::Owned(format!("{} {}", kind.icon(), title)),
        _ => Cow::Borrowed(kind.badge()),
    };
    let mut hdr_children = header_row.children_mut();
    let mut badge = hdr_children.push_default();
    next_md_id(node_id_seq, |title_id| {
        init_semantic_text_node(
            &mut badge,
            title_id,
            &badge_text,
            SemanticTag::Strong,
            &["ae-callout-title", "ae-form-label"],
        );
    });
    let mut ls = badge.layout_style_mut();
    let mut ts = ls.text_style_mut();
    ts.set_font_weight(600);
    ts.color_mut().set_token_key(kind.accent_token());
}

/// Removes a leading `[!NOTE]`-style marker from a blockquote's first
/// paragraph, returning the kind and optional custom title it named (`C-3` / `C-5`).
pub(super) fn strip_callout_marker(
    paragraph: &mut UINode,
) -> Option<(CalloutKind, Option<String>)> {
    if paragraph.children().is_empty() {
        let head = paragraph.text_value().to_str().ok()?;
        let (kind, custom_title, rest) = CalloutKind::split_marker(head)?;
        let rest_owned = rest.trim_start().to_string();
        paragraph.set_text_value(&rest_owned);
        return Some((kind, custom_title));
    }

    let (kind, custom_title, rest_owned) = {
        let first_view = paragraph.children().get(0)?;
        let head = first_view.text_value().to_str().ok()?;
        let (kind, custom_title, rest) = CalloutKind::split_marker(head)?;
        (kind, custom_title, rest.trim_start().to_string())
    };
    if rest_owned.is_empty() {
        // When `[!NOTE]` is followed by formatted inline children (e.g. `> [!NOTE]\n> **Bold**`),
        // child 0 was only the marker text (`"[!NOTE] "`) and is now empty. Remove child 0
        // (and any immediately following hard-break `<br>`) so no empty leading Span remains
        // (`C-5`).
        let mut skip = 1;
        if let Some(second) = paragraph.children().get(1) {
            if second.semantic_tag() == SemanticTag::Br {
                skip = 2;
            }
        }
        let remaining: Vec<UINode> =
            paragraph.children().iter().skip(skip).map(|c| c.to_owned()).collect();
        let mut runs = paragraph.children_mut();
        runs.clear();
        for child in remaining {
            runs.push(child);
        }
    } else {
        let mut runs = paragraph.children_mut();
        let mut first = runs.get_mut(0)?;
        first.set_text_value(&rest_owned);
    }
    Some((kind, custom_title))
}

/// Everything a fence info string carries beyond the language.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FenceInfo {
    pub lang: String,
    pub title: Option<String>,
    pub show_line_numbers: bool,
    /// 1-based line numbers to emphasise, expanded from `{2,4-6}`.
    pub highlight_lines: Vec<u32>,
}

/// Ceiling on expanded highlight ranges.
pub(super) const MAX_HIGHLIGHT_LINES: usize = 1024;

impl FenceInfo {
    pub(super) fn parse(info: &str) -> FenceInfo {
        let trimmed = info.trim();
        if trimmed.is_empty() {
            return FenceInfo { lang: "plaintext".to_string(), ..FenceInfo::default() };
        }
        // Fast path (`P-3`): a bare single-token language like `rust`, `bash`, or `mermaid`
        // with no `{...}`, `=`, or whitespace needs zero intermediate String allocations.
        if !trimmed.contains([' ', '\t', '{', '='])
            && !trimmed.eq_ignore_ascii_case("showlinenumbers")
            && !trimmed.eq_ignore_ascii_case("linenums")
        {
            return FenceInfo { lang: trimmed.to_string(), ..FenceInfo::default() };
        }

        let mut out = FenceInfo::default();
        let mut remainder = trimmed.to_string();
        if let Some(open) = remainder.find('{') {
            if let Some(close) = remainder[open..].find('}').map(|i| open + i) {
                out.highlight_lines = parse_line_ranges(&remainder[open + 1..close]);
                remainder.replace_range(open..=close, " ");
            }
        }

        out.title = extract_quoted_attribute(&remainder, "title");
        for token in remainder.split_whitespace() {
            if token.eq_ignore_ascii_case("showlinenumbers")
                || token.eq_ignore_ascii_case("linenums")
            {
                out.show_line_numbers = true;
            }
        }

        out.lang = remainder
            .split_whitespace()
            .next()
            .filter(|t| !t.contains('=') && !t.eq_ignore_ascii_case("showlinenumbers"))
            .unwrap_or("plaintext")
            .to_string();
        if out.lang.is_empty() {
            out.lang = "plaintext".to_string();
        }
        out
    }
}

/// Expands `2,4-6` into `[2, 4, 5, 6]`, ignoring anything unparseable.
fn parse_line_ranges(spec: &str) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    for part in spec.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (start, end) = match part.split_once('-') {
            Some((a, b)) => (a.trim().parse::<u32>(), b.trim().parse::<u32>()),
            None => (part.parse::<u32>(), part.parse::<u32>()),
        };
        let (Ok(start), Ok(end)) = (start, end) else {
            continue;
        };
        if end < start {
            continue;
        }
        for n in start..=end {
            if out.len() >= MAX_HIGHLIGHT_LINES {
                return out;
            }
            out.push(n);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Reads `name="value"` / `name='value'` / `name=value` out of a fence info string.
fn extract_quoted_attribute(info: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=");
    let at = info.find(&needle)? + needle.len();
    let rest = &info[at..];
    let mut chars = rest.chars();
    match chars.next() {
        Some(quote @ ('"' | '\'')) => {
            let body: String = chars.take_while(|c| *c != quote).collect();
            (!body.is_empty()).then_some(body)
        }
        Some(_) => {
            let body: String = rest.chars().take_while(|c| !c.is_whitespace()).collect();
            (!body.is_empty()).then_some(body)
        }
        None => None,
    }
}

/// Ensures every `UINode` in the subtree has a non-empty deterministic `id` using stack buffers
/// (`P-5`). Subtrees with a precomputed `lfh` (`desktop_sidebar` and `mobile_drawer`) already carry
/// page-invariant deterministic IDs and are skipped in O(1) (`P-4` / `I-4`).
pub(crate) fn ensure_all_node_ids(
    mut node: layout_rust_proto::UINodeMut<'_>,
    node_id_seq: &mut NodeIdSeq<'_>,
) {
    if !node.lfh().is_empty() {
        return;
    }
    if node.id().is_empty() {
        node_id_seq.next(|id_str| {
            node.set_id(id_str);
        });
    }
    let len = node.children().len();
    for i in 0..len {
        if let Some(child) = node.children_mut().get_mut(i) {
            ensure_all_node_ids(child, node_id_seq);
        }
    }
}

/// True when a Mermaid block opts into RTL mirroring with
/// `%%{aether: {mirrorInRtl: true}}%%` (whitespace-insensitive).
pub(super) fn mermaid_wants_rtl_mirror(code: &str) -> bool {
    code.lines().any(|line| {
        let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
        compact.starts_with("%%{aether:") && compact.contains("mirrorInRtl:true")
    })
}

/// Swaps `LR`↔`RL` on the diagram header (`flowchart LR`, `graph LR`) and on
/// `direction LR` statements so a left-to-right flow reads right-to-left.
/// Vertical directions (`TB`/`TD`/`BT`) are left alone.
pub(super) fn mirror_mermaid_direction(code: &str) -> String {
    fn swap(word: &str) -> Option<&'static str> {
        match word {
            "LR" => Some("RL"),
            "RL" => Some("LR"),
            _ => None,
        }
    }
    let mut out = String::with_capacity(code.len());
    let mut seen_header = false;
    for line in code.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let indent = &line[..line.len() - trimmed.len()];
        let body = trimmed.trim_end_matches(['\n', '\r']);
        let eol = &trimmed[body.len()..];
        let mut words = body.split_whitespace();
        let first = words.next().unwrap_or("");
        let second = words.next().unwrap_or("");
        let is_header = !seen_header
            && !body.is_empty()
            && !body.starts_with("%%")
            && matches!(first, "flowchart" | "graph" | "flowchart-elk");
        let is_direction_stmt = first == "direction";
        if !body.is_empty() && !body.starts_with("%%") {
            seen_header = true;
        }
        if is_header || is_direction_stmt {
            if let Some(swapped) = swap(second.trim_end_matches(';')) {
                let rest_start = body.find(second).unwrap_or(body.len());
                out.push_str(indent);
                out.push_str(&body[..rest_start]);
                out.push_str(swapped);
                out.push_str(&body[rest_start + 2..]);
                out.push_str(eol);
                continue;
            }
        }
        out.push_str(line);
    }
    out
}

/// Initializes a ```` ```mermaid ```` card directly in-place on `mermaid_card`'s arena (`P-1`).
pub(super) fn init_mermaid_card(
    mermaid_card: &mut UINodeMut<'_>,
    code_str: &str,
    file_path: &str,
    node_id_seq: &mut NodeIdSeq<'_>,
    meta: &mut DocMetadata,
    sink: &mut DiagnosticSink,
) {
    let diagram_id = format!("diag_{:08x}", aether_common::fnv1a_64(code_str.as_bytes()) as u32);
    let mirrored_src;
    let diagram_src = if crate::doc_shell::is_rtl_doc(meta) && mermaid_wants_rtl_mirror(code_str) {
        mirrored_src = mirror_mermaid_direction(code_str);
        mirrored_src.as_str()
    } else {
        code_str
    };
    let tab_key = format!("tab_{diagram_id}");
    meta.initial_state.push((tab_key.clone(), "diagram".to_string()));

    next_md_id(node_id_seq, |id| {
        init_node(mermaid_card, id, NodeType::Stack, &["ae-doc-card", "ae-doc-card-secondary"]);
    });
    mermaid_card.set_tracking_type("MermaidDiagram");
    {
        let mut ls = mermaid_card.layout_style_mut();
        ls.set_direction(layout_rust_proto::StackDirection::Vertical);
        ls.set_gap(dp(10.0));
        set_card_surface_style(&mut ls);
    }

    let mut card_children = mermaid_card.children_mut();

    // Header bar: Segmented tab switcher [ Diagram | Source ] + Copy button
    {
        let mut header = card_children.push_default();
        next_md_id(node_id_seq, |id| {
            init_node(&mut header, id, NodeType::Stack, &[]);
        });
        header.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
        header
            .layout_style_mut()
            .set_justify_content(layout_rust_proto::CssJustifyContent::SpaceBetween);
        header.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Center);

        let mut hdr_children = header.children_mut();
        {
            let mut seg_control = hdr_children.push_default();
            next_md_id(node_id_seq, |id| {
                init_node(&mut seg_control, id, NodeType::Stack, &[CLASS_SEGMENT]);
            });
            seg_control
                .layout_style_mut()
                .set_direction(layout_rust_proto::StackDirection::Horizontal);
            seg_control.set_a11y_role("tablist");

            let mut seg_children = seg_control.children_mut();
            {
                let mut tab_diag_btn = seg_children.push_default();
                next_md_id(node_id_seq, |id| {
                    init_button_base(
                        &mut tab_diag_btn,
                        id,
                        "📊 Diagram",
                        ComponentVariant::Secondary,
                    );
                });
                tab_diag_btn.class_selectors_mut().push("ae-doc-tab-btn");
                tab_diag_btn.set_a11y_role("tab");
                push_tap_set_string_state(&mut tab_diag_btn, &tab_key, "diagram");
                push_tab_selection_bindings_mut(&mut tab_diag_btn, &tab_key, "diagram", true);
            }

            {
                let mut tab_src_btn = seg_children.push_default();
                next_md_id(node_id_seq, |id| {
                    init_button_base(
                        &mut tab_src_btn,
                        id,
                        "📄 Source",
                        ComponentVariant::Ghost,
                    );
                });
                tab_src_btn.class_selectors_mut().push("ae-doc-tab-btn");
                tab_src_btn.set_a11y_role("tab");
                push_tap_set_string_state(&mut tab_src_btn, &tab_key, "source");
                push_tab_selection_bindings_mut(&mut tab_src_btn, &tab_key, "source", false);
            }
        }

        {
            let copied_key = format!("copy_{diagram_id}");
            meta.initial_state.push((copied_key.clone(), "false".to_string()));
            let mut copy_btn = hdr_children.push_default();
            next_md_id(node_id_seq, |id| {
                init_copy_icon_button(&mut copy_btn, id, code_str, &copied_key);
            });
        }
    }

    // Tab 1: Pure Cross-Platform `NodeType::Svg` (`SvgElement` tree, zero `html_source`)
    {
        let mut svg_node = card_children.push_default();
        next_md_id(node_id_seq, |id| {
            crate::mermaid::validate_and_compile_mermaid_into_node(
                &mut svg_node,
                id,
                diagram_src,
                "default",
                file_path,
                sink,
            );
        });
        push_state_eq_binding(&mut svg_node, "conditional_render", &tab_key, "diagram", true);
    }

    // Tab 2: Original Mermaid source code (`SemanticTag::Details`)
    {
        let mut source_details = card_children.push_default();
        next_md_id(node_id_seq, |id| {
            init_semantic_node(&mut source_details, id, NodeType::Stack, SemanticTag::Details, &[]);
        });
        source_details
            .layout_style_mut()
            .set_direction(layout_rust_proto::StackDirection::Vertical);
        source_details.set_details_open(true);
        push_state_eq_binding(&mut source_details, "conditional_render", &tab_key, "source", false);

        let mut sd_children = source_details.children_mut();
        {
            let mut summary_node = sd_children.push_default();
            next_md_id(node_id_seq, |id| {
                init_semantic_text_node(
                    &mut summary_node,
                    id,
                    "Source details",
                    SemanticTag::Summary,
                    &[],
                );
            });
        }
        {
            let mut pre_code = sd_children.push_default();
            next_md_id(node_id_seq, |id| {
                init_semantic_text_node(
                    &mut pre_code,
                    id,
                    code_str,
                    SemanticTag::Pre,
                    &["ae-doc-pre", "language-mermaid"],
                );
            });
            let mut pre_ls = pre_code.layout_style_mut();
            pre_ls.set_layout_direction(LayoutDirection::Ltr);
            pre_ls.text_style_mut().set_font_family("monospace");
            pre_ls.text_style_mut().set_font_size(dp(13.0));
            pre_ls.text_style_mut().set_line_height(dp(20.0));
            set_insets_all(&mut pre_ls.padding_mut(), SPACE_MD);
            set_radius_all(&mut pre_ls.radius_mut(), SPACE_SM);
            pre_ls.background_color_mut().set_token_key(TOKEN_SURFACE_VARIANT);
        }
    }
}

/// Initializes an ordinary fenced code block card directly in-place on `code_box`'s arena (`P-1`).
pub(super) fn init_code_card(
    code_box: &mut UINodeMut<'_>,
    fence: &FenceInfo,
    code_str: &str,
    node_id_seq: &mut NodeIdSeq<'_>,
    meta: &mut DocMetadata,
) {
    let lang = fence.lang.as_str();
    next_md_id(node_id_seq, |id| {
        init_node(code_box, id, NodeType::Stack, &["ae-doc-code-block"]);
    });
    code_box.set_tracking_type("CodeBlock");
    {
        let mut ls = code_box.layout_style_mut();
        ls.set_direction(layout_rust_proto::StackDirection::Vertical);
        set_code_card_surface_style(&mut ls);
    }

    code_box.data_attributes_mut().insert("code-language", lang);
    if let Some(ref title) = fence.title {
        code_box.data_attributes_mut().insert("code-title", title.as_str());
    }
    if fence.show_line_numbers {
        code_box.data_attributes_mut().insert("code-line-numbers", "true");
    }
    if !fence.highlight_lines.is_empty() {
        let joined =
            fence.highlight_lines.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        code_box.data_attributes_mut().insert("code-highlight-lines", joined.as_str());
    }

    let mut box_children = code_box.children_mut();

    // Header bar
    {
        let mut header = box_children.push_default();
        next_md_id(node_id_seq, |id| {
            init_node(&mut header, id, NodeType::Stack, &["ae-doc-code-header"]);
        });
        {
            let mut hdr_ls = header.layout_style_mut();
            hdr_ls.set_direction(layout_rust_proto::StackDirection::Horizontal);
            hdr_ls.set_justify_content(layout_rust_proto::CssJustifyContent::SpaceBetween);
            hdr_ls.set_align_items(layout_rust_proto::CssAlign::Center);
            set_code_header_style(&mut hdr_ls);
        }

        let mut hdr_children = header.children_mut();
        {
            let mut header_left = hdr_children.push_default();
            next_md_id(node_id_seq, |id| {
                init_node(&mut header_left, id, NodeType::Stack, &[]);
            });
            header_left
                .layout_style_mut()
                .set_direction(layout_rust_proto::StackDirection::Horizontal);
            header_left.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Center);
            header_left.layout_style_mut().set_gap(dp(SPACE_SM));
            let mut hl_children = header_left.children_mut();
            if let Some(ref title) = fence.title {
                let mut title_node = hl_children.push_default();
                next_md_id(node_id_seq, |id| {
                    init_semantic_text_node(
                        &mut title_node,
                        id,
                        title,
                        SemanticTag::Strong,
                        &["ae-code-title", "ae-form-label"],
                    );
                });
                title_node.layout_style_mut().text_style_mut().set_font_weight(600);
            }
            let mut lang_label = hl_children.push_default();
            next_md_id(node_id_seq, |id| {
                init_text_node(
                    &mut lang_label,
                    id,
                    lang,
                    &["ae-badge", "ae-badge-secondary", "ae-badge-xs"],
                );
            });
        }

        {
            let mut copy_btn = hdr_children.push_default();
            let copied_key = next_md_id(node_id_seq, |id| {
                let key = format!("copy_code_{id}");
                init_copy_icon_button(&mut copy_btn, id, code_str, &key);
                key
            });
            meta.initial_state.push((copied_key, "false".to_string()));
        }
    }

    // Pre / Code container
    let lang_class = format!("language-{lang}");
    if fence.show_line_numbers || !fence.highlight_lines.is_empty() {
        let mut listing = box_children.push_default();
        next_md_id(node_id_seq, |id| {
            init_semantic_node(
                &mut listing,
                id,
                NodeType::Stack,
                SemanticTag::Pre,
                &["ae-doc-pre", &lang_class],
            );
        });
        {
            let mut ls = listing.layout_style_mut();
            ls.set_layout_direction(LayoutDirection::Ltr);
            ls.set_direction(layout_rust_proto::StackDirection::Vertical);
            ls.text_style_mut().set_font_family("monospace");
            ls.text_style_mut().set_font_size(dp(13.0));
            ls.text_style_mut().set_line_height(dp(20.0));
            set_insets(&mut ls.padding_mut(), SPACE_MD, SPACE_LG, SPACE_MD, SPACE_LG);
            ls.background_color_mut().set_token_key(TOKEN_SURFACE_VARIANT);
        }
        let total = code_str.lines().count();
        let gutter_width = total.to_string().len();
        let mut listing_children = listing.children_mut();
        for (index, line) in code_str.lines().enumerate() {
            let number = index as u32 + 1;
            let mut row = listing_children.push_default();
            next_md_id(node_id_seq, |id| {
                init_node(&mut row, id, NodeType::Stack, &[]);
            });
            row.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
            row.layout_style_mut().set_gap(dp(SPACE_MD));
            if fence.highlight_lines.contains(&number) {
                row.layout_style_mut().background_color_mut().set_token_key(TOKEN_SURFACE_VARIANT);
                row.class_selectors_mut().push("ae-code-line-highlight");
            }
            let mut row_children = row.children_mut();
            if fence.show_line_numbers {
                let mut gutter = row_children.push_default();
                next_md_id(node_id_seq, |id| {
                    init_text_node(
                        &mut gutter,
                        id,
                        &format!("{number:>gutter_width$}"),
                        &["ae-code-gutter"],
                    );
                });
                gutter.layout_style_mut().text_style_mut().set_font_family("monospace");
                gutter.set_a11y_role("presentation");
            }
            let mut code_cell = row_children.push_default();
            next_md_id(node_id_seq, |id| {
                init_semantic_text_node(&mut code_cell, id, line, SemanticTag::Code, &[]);
            });
            populate_syntax_highlight_runs(&mut code_cell, lang, line);
            code_cell.layout_style_mut().text_style_mut().set_font_family("monospace");
        }
    } else {
        let mut pre_node = box_children.push_default();
        next_md_id(node_id_seq, |id| {
            init_semantic_text_node(
                &mut pre_node,
                id,
                code_str,
                SemanticTag::Pre,
                &["ae-doc-pre", &lang_class],
            );
        });
        populate_syntax_highlight_runs(&mut pre_node, lang, code_str);
        let mut pre_ls = pre_node.layout_style_mut();
        pre_ls.set_layout_direction(LayoutDirection::Ltr);
        pre_ls.text_style_mut().set_font_family("monospace");
        pre_ls.text_style_mut().set_font_size(dp(13.0));
        pre_ls.text_style_mut().set_line_height(dp(20.0));
        set_insets(&mut pre_ls.padding_mut(), SPACE_MD, SPACE_LG, SPACE_MD, SPACE_LG);
        pre_ls.background_color_mut().set_token_key(TOKEN_SURFACE_VARIANT);
    }
}

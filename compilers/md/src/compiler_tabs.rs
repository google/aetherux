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

//! Tab blocks: extraction, synced selection state and tab group nodes.

use super::*;

/// Zero-copy `Cow<'_, str>` fast path for `extract_markdown_tab_blocks` (`P-2`).
/// Immediately borrows `content` when neither `===`, `:::`, nor multiline `: ... :` table
/// continuation rows appear in the document.
pub fn extract_markdown_tab_blocks_cow(
    content: &str,
) -> (Cow<'_, str>, Vec<Vec<(String, String, String)>>) {
    if let Some(clean) = blank_block_html_comments(content) {
        let (rewritten, groups) = extract_markdown_tab_blocks_cow(&clean);
        return (Cow::Owned(rewritten.into_owned()), groups);
    }
    if !content.contains("===")
        && !content.contains(":::")
        && !has_multiline_table_continuation(content)
    {
        return (Cow::Borrowed(content), Vec::new());
    }
    let (rewritten, groups) = extract_markdown_tab_blocks_slow(content);
    (Cow::Owned(rewritten), groups)
}

/// Blanks block-level HTML comments (`<!-- ... -->` alone on its lines, possibly spanning
/// several, outside code fences), keeping line numbers. They are invisible on the page but can
/// sit between a tab header and its fence: the docs' snippet type-check reads its hidden
/// `<!-- snippet: ... -->` context from them. `None` when there is nothing to blank.
pub fn blank_block_html_comments(content: &str) -> Option<String> {
    if !content.contains("<!--") {
        return None;
    }
    let mut out: Vec<&str> = Vec::new();
    let mut changed = false;
    let mut fence: Option<(u8, usize)> = None;
    let mut in_comment = false;
    for line in content.split('\n') {
        let trimmed = line.trim();
        if in_comment {
            out.push("");
            if let Some(end) = trimmed.find("-->") {
                in_comment = false;
                if !trimmed[end + 3..].trim().is_empty() {
                    // Text after the comment on its closing line: not a pure comment block.
                    return None;
                }
            }
            continue;
        }
        if let Some((fb, fl)) = fence {
            if is_closing_fence(trimmed, fb, fl) {
                fence = None;
            }
            out.push(line);
            continue;
        }
        if let Some((fb, fl, _)) = parse_opening_fence(trimmed) {
            fence = Some((fb, fl));
            out.push(line);
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("<!--") {
            match rest.find("-->") {
                Some(end) if rest[end + 3..].trim().is_empty() => {}
                Some(_) => {
                    out.push(line);
                    continue;
                }
                None => in_comment = true,
            }
            out.push("");
            changed = true;
            continue;
        }
        out.push(line);
    }
    (changed && !in_comment).then(|| out.join("\n"))
}

#[inline]
fn is_multiline_table_continuation_line(trimmed: &str) -> bool {
    trimmed.len() >= 3
        && trimmed.starts_with(':')
        && trimmed.ends_with(':')
        && !trimmed.starts_with(":::")
}

#[inline]
fn has_multiline_table_continuation(content: &str) -> bool {
    if !content.contains("\n:") && !content.contains("\n :") {
        return false;
    }
    content.lines().any(|line| is_multiline_table_continuation_line(line.trim()))
}

fn split_unescaped_table_cells(inner: &str, sep: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut escaped = false;
    for (idx, c) in inner.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == sep {
            parts.push(&inner[start..idx]);
            start = idx + c.len_utf8();
        }
    }
    parts.push(&inner[start..]);
    parts
}

fn normalize_multiline_table_cell(cell: &str, is_continuation: bool) -> String {
    let mut out = String::with_capacity(cell.len());
    let mut chars = cell.chars().peekable();
    let mut in_code_span = false;
    while let Some(c) = chars.next() {
        if c == '`' {
            in_code_span = !in_code_span;
            out.push(c);
        } else if c == '\\' {
            match chars.peek().copied() {
                Some(':') => {
                    let _ = chars.next();
                    out.push(':');
                }
                Some(next_c) => {
                    let _ = chars.next();
                    out.push('\\');
                    out.push(next_c);
                }
                None => out.push('\\'),
            }
        } else if is_continuation && c == '|' {
            out.push('\\');
            out.push('|');
        } else {
            out.push(c);
        }
    }
    out
}

/// Extracts tabbed code block sections (`=== "Title"`) and normalizes Docusaurus `:::note`
/// admonitions while respecting outer fenced code blocks (` ``` ` / `~~~`).
pub fn extract_markdown_tab_blocks(content: &str) -> (String, Vec<Vec<(String, String, String)>>) {
    let (cow, groups) = extract_markdown_tab_blocks_cow(content);
    (cow.into_owned(), groups)
}

/// Detects an opening CommonMark code fence (` ``` ` or `~~~` of length >= 3), returning
/// `(fence_byte, fence_len, info_string)`.
#[inline]
fn parse_opening_fence(trimmed: &str) -> Option<(u8, usize, &str)> {
    let first = *trimmed.as_bytes().first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let count = trimmed.bytes().take_while(|&b| b == first).count();
    if count < 3 {
        return None;
    }
    let rest = &trimmed[count..];
    if first == b'`' && rest.contains('`') {
        return None;
    }
    Some((first, count, rest.trim()))
}

/// Checks whether `trimmed` closes an active fence of `(fence_byte, fence_len)`.
#[inline]
fn is_closing_fence(trimmed: &str, fence_byte: u8, fence_len: usize) -> bool {
    if trimmed.as_bytes().first() != Some(&fence_byte) {
        return false;
    }
    let count = trimmed.bytes().take_while(|&b| b == fence_byte).count();
    count >= fence_len && trimmed[count..].trim().is_empty()
}

fn extract_markdown_tab_blocks_slow(content: &str) -> (String, Vec<Vec<(String, String, String)>>) {
    let lines: Vec<&str> = content.lines().collect();
    let mut out = Vec::with_capacity(lines.len());
    let mut tab_groups: Vec<Vec<(String, String, String)>> = Vec::new();
    let mut i = 0;
    let mut in_outer_fence: Option<(u8, usize)> = None;

    let is_tab_header = |line: &str| -> Option<String> {
        let trimmed = line.trim();
        let stripped = if let Some(s) = trimmed.strip_prefix("\\===") {
            s.trim()
        } else if let Some(s) = trimmed.strip_prefix("===") {
            s.trim()
        } else {
            return None;
        };
        if (stripped.starts_with('"') && stripped.ends_with('"') && stripped.len() >= 2)
            || (stripped.starts_with('\'') && stripped.ends_with('\'') && stripped.len() >= 2)
        {
            Some(stripped[1..stripped.len() - 1].to_string())
        } else {
            None
        }
    };

    while i < lines.len() {
        let trimmed_line = lines[i].trim_start();
        if let Some((fence_byte, fence_len)) = in_outer_fence {
            if is_closing_fence(trimmed_line, fence_byte, fence_len) {
                in_outer_fence = None;
            }
            out.push(Cow::Borrowed(lines[i]));
            i += 1;
            continue;
        } else if let Some((fence_byte, fence_len, _)) = parse_opening_fence(trimmed_line) {
            in_outer_fence = Some((fence_byte, fence_len));
            out.push(Cow::Borrowed(lines[i]));
            i += 1;
            continue;
        }

        // Docusaurus `:::note` / `:::tip[Custom Title]` / `:::warning Custom Title` (`C-3`)
        if let Some(after_colons) = trimmed_line.strip_prefix(":::") {
            let kind_and_title = after_colons.trim();
            if !kind_and_title.is_empty() {
                let (raw_kind, custom_title) =
                    if let Some((k, rest)) = kind_and_title.split_once('[') {
                        let title = rest.strip_suffix(']').unwrap_or(rest).trim();
                        (k.trim(), (!title.is_empty()).then_some(title))
                    } else if let Some((k, rest)) = kind_and_title.split_once(char::is_whitespace) {
                        let title = rest.trim();
                        (k.trim(), (!title.is_empty()).then_some(title))
                    } else {
                        (kind_and_title, None)
                    };
                let kind = raw_kind.to_ascii_lowercase();
                let alert_name = match kind.as_str() {
                    "note" | "info" => Some("NOTE"),
                    "tip" | "success" => Some("TIP"),
                    "important" => Some("IMPORTANT"),
                    "warning" | "warn" => Some("WARNING"),
                    "caution" | "danger" | "error" => Some("CAUTION"),
                    _ => None,
                };
                if let Some(name) = alert_name {
                    if let Some(title) = custom_title {
                        out.push(Cow::Owned(format!("> [!{name}:{title}]")));
                    } else {
                        out.push(Cow::Owned(format!("> [!{name}]")));
                    }
                    i += 1;
                    while i < lines.len() && lines[i].trim() != ":::" {
                        out.push(Cow::Owned(format!("> {}", lines[i])));
                        i += 1;
                    }
                    if i < lines.len() && lines[i].trim() == ":::" {
                        i += 1;
                    }
                    out.push(Cow::Borrowed(""));
                    continue;
                }
            }
        }

        if is_tab_header(lines[i]).is_some() {
            let block_start = i;
            let mut current_group: Vec<(String, String, String)> = Vec::new();

            while i < lines.len() {
                let label = match is_tab_header(lines[i]) {
                    Some(l) => l,
                    None => break,
                };
                i += 1;

                while i < lines.len() && lines[i].trim().is_empty() {
                    i += 1;
                }

                if i >= lines.len() {
                    current_group.push((label, "plaintext".to_string(), String::new()));
                    break;
                }

                let raw_first_line = lines[i];
                let first_line = raw_first_line.trim_start();
                let fence_indent = raw_first_line.len() - first_line.len();
                let mut code_lines: Vec<&str> = Vec::new();
                let mut detected_lang = "plaintext".to_string();

                if let Some((fence_byte, fence_len, info_str)) =
                    parse_opening_fence(first_line.trim_end())
                {
                    if !info_str.is_empty() {
                        detected_lang =
                            info_str.split_whitespace().next().unwrap_or("plaintext").to_string();
                    }
                    i += 1;
                    while i < lines.len()
                        && !is_closing_fence(lines[i].trim(), fence_byte, fence_len)
                    {
                        let raw_code_line = lines[i];
                        let strip_spaces = raw_code_line
                            .bytes()
                            .take(fence_indent)
                            .take_while(|&b| b == b' ')
                            .count();
                        code_lines.push(&raw_code_line[strip_spaces..]);
                        i += 1;
                    }
                    if i < lines.len() && is_closing_fence(lines[i].trim(), fence_byte, fence_len) {
                        i += 1;
                    }
                    current_group.push((
                        label,
                        detected_lang,
                        code_lines.join("\n").trim().to_string(),
                    ));
                } else {
                    while i < lines.len() {
                        if is_tab_header(lines[i]).is_some()
                            || lines[i].trim().starts_with('#')
                            || (lines[i].trim().starts_with("---")
                                && lines[i].trim().chars().all(|c| c == '-'))
                        {
                            break;
                        }
                        let raw_code_line = lines[i];
                        let strip_spaces = raw_code_line
                            .bytes()
                            .take(fence_indent)
                            .take_while(|&b| b == b' ')
                            .count();
                        code_lines.push(&raw_code_line[strip_spaces..]);
                        i += 1;
                    }
                    current_group.push((
                        label,
                        "plaintext".to_string(),
                        code_lines.join("\n").trim().to_string(),
                    ));
                }

                while i < lines.len() && lines[i].trim().is_empty() {
                    i += 1;
                }

                if i < lines.len() && is_tab_header(lines[i]).is_none() {
                    break;
                }
            }

            let placeholder = format!("{}{}", TAB_GROUP_SENTINEL_PREFIX, tab_groups.len());
            tab_groups.push(current_group);
            let consumed = i - block_start;
            out.push(Cow::Borrowed(""));
            out.push(Cow::Owned(placeholder));
            for _ in 0..consumed.saturating_sub(2) {
                out.push(Cow::Borrowed(""));
            }
        } else if trimmed_line.starts_with('|')
            && trimmed_line.trim_end().ends_with('|')
            && trimmed_line.trim_end().len() >= 2
            && i + 1 < lines.len()
            && is_multiline_table_continuation_line(lines[i + 1].trim())
        {
            let base_trimmed = trimmed_line.trim_end();
            let base_inner = &base_trimmed[1..base_trimmed.len() - 1];
            let mut cells: Vec<String> = split_unescaped_table_cells(base_inner, '|')
                .into_iter()
                .map(|c| normalize_multiline_table_cell(c.trim(), false))
                .collect();
            i += 1;
            while i < lines.len() && is_multiline_table_continuation_line(lines[i].trim()) {
                let cont_trimmed = lines[i].trim();
                let cont_inner = &cont_trimmed[1..cont_trimmed.len() - 1];
                for (col_idx, cont_raw) in
                    split_unescaped_table_cells(cont_inner, ':').into_iter().enumerate()
                {
                    let piece = normalize_multiline_table_cell(cont_raw.trim(), true);
                    if !piece.is_empty() && col_idx < cells.len() {
                        if !cells[col_idx].is_empty() {
                            cells[col_idx].push(' ');
                        }
                        cells[col_idx].push_str(&piece);
                    }
                }
                i += 1;
            }
            out.push(Cow::Owned(format!("| {} |", cells.join(" | "))));
        } else {
            out.push(Cow::Borrowed(lines[i]));
            i += 1;
        }
    }

    (out.join("\n"), tab_groups)
}

/// Persistent `useStorage` state key shared across all documentation pages for authoring
/// framework / dialect tab groups (`Compose` · `SwiftUI` · `JSX` · `Flutter`).
pub(super) const DOC_DIALECT_STORAGE_KEY: &str = "storage.ae_doc_dialect";

fn strip_tab_label_qualifier(label: &str) -> &str {
    let trimmed = label.trim();
    match trimmed.find(" (") {
        Some(idx) => trimmed[..idx].trim(),
        None => trimmed,
    }
}

fn is_authoring_dialect_label(base: &str) -> bool {
    matches!(
        base.to_ascii_lowercase().as_str(),
        "compose"
            | "kotlin"
            | "swiftui"
            | "swift"
            | "jsx"
            | "tsx"
            | "typescript"
            | "flutter"
            | "dart"
    )
}

fn is_doc_dialect_tab_label(base: &str) -> bool {
    is_authoring_dialect_label(base) || base.eq_ignore_ascii_case("markdown")
}

/// Resolves the persistent `storage.*` key for `tab_group`.
///
/// Authoring dialect tab groups (`Compose` / `SwiftUI` / `JSX` / `Flutter`, plus optional
/// `Markdown` on `i18n.md`) bind to [`DOC_DIALECT_STORAGE_KEY`] (`storage.ae_doc_dialect`) so
/// choosing a language tab persists across every documentation page and session. Non-dialect tab
/// groups (such as platform host guides or package managers) bind to a deterministic FNV-1a
/// content-addressed `storage.ae_doc_tab_<hash>` key.
pub(super) fn resolve_tab_group_storage_key(tab_group: &[(String, String, String)]) -> String {
    let dialect_count = tab_group
        .iter()
        .filter(|(label, _, _)| is_authoring_dialect_label(strip_tab_label_qualifier(label)))
        .count();
    let all_dialect_compatible = !tab_group.is_empty()
        && tab_group
            .iter()
            .all(|(label, _, _)| is_doc_dialect_tab_label(strip_tab_label_qualifier(label)));
    if all_dialect_compatible && dialect_count >= 2 {
        return DOC_DIALECT_STORAGE_KEY.to_string();
    }
    let mut hash: u32 = 0x811c_9dc5;
    for (idx, (label, _, _)) in tab_group.iter().enumerate() {
        if idx > 0 {
            hash = hash.wrapping_mul(0x0100_0193);
        }
        for &b in label.trim().as_bytes() {
            hash ^= u32::from(b);
            hash = hash.wrapping_mul(0x0100_0193);
        }
    }
    format!("storage.ae_doc_tab_{hash:08x}")
}

pub(super) fn push_tab_selection_bindings_mut(
    button: &mut UINodeMut<'_>,
    state_key: &str,
    expected: &str,
    selected_by_default: bool,
) {
    push_state_ternary_style_override(
        button,
        layout_rust_proto::StyleField::Background,
        state_key,
        expected,
        selected_by_default,
        "var(--color-surface)",
        "transparent",
    );
    push_state_ternary_style_override(
        button,
        layout_rust_proto::StyleField::BorderColor,
        state_key,
        expected,
        selected_by_default,
        "var(--color-border)",
        "transparent",
    );
    push_state_ternary_style_override(
        button,
        layout_rust_proto::StyleField::Opacity,
        state_key,
        expected,
        selected_by_default,
        "1.0",
        "0.65",
    );
}

fn push_tab_group_selection_bindings_mut(
    button: &mut UINodeMut<'_>,
    state_key: &str,
    tab_group: &[(String, String, String)],
    active_idx: usize,
) {
    crate::doc_shell::push_tab_ternary_style_override(
        button,
        layout_rust_proto::StyleField::Background,
        state_key,
        tab_group,
        active_idx,
        "var(--color-surface)",
        "transparent",
    );
    crate::doc_shell::push_tab_ternary_style_override(
        button,
        layout_rust_proto::StyleField::BorderColor,
        state_key,
        tab_group,
        active_idx,
        "var(--color-border)",
        "transparent",
    );
    crate::doc_shell::push_tab_ternary_style_override(
        button,
        layout_rust_proto::StyleField::Opacity,
        state_key,
        tab_group,
        active_idx,
        "1.0",
        "0.65",
    );
}

fn init_pure_tab_group_node(
    card: &mut UINodeMut<'_>,
    tab_group: &[(String, String, String)],
    group_idx: usize,
) {
    let storage_key = resolve_tab_group_storage_key(tab_group);
    init_pure_tab_group_node_with_state_key(card, tab_group, group_idx, &storage_key);
}

pub(super) fn init_pure_tab_group_node_with_state_key(
    card: &mut UINodeMut<'_>,
    tab_group: &[(String, String, String)],
    group_idx: usize,
    group_id: &str,
) {
    card.set_semantic_tag(SemanticTag::Unspecified);
    with_prefixed_id("ae_tab_group_", group_idx, |id| {
        init_node(card, id, NodeType::Stack, &[CLASS_DOC_TABS]);
    });
    card.set_tracking_type("Tabs");
    {
        let mut ls = card.layout_style_mut();
        ls.set_direction(layout_rust_proto::StackDirection::Vertical);
        set_code_card_surface_style(&mut ls);
    }

    let mut card_children = card.children_mut();

    // 1. Header bar: Segmented control
    {
        let mut header = card_children.push_default();
        with_prefixed_id("ae_tab_header_", group_idx, |id| {
            init_node(&mut header, id, NodeType::Stack, &["ae-doc-code-header"]);
        });
        {
            let mut hdr_ls = header.layout_style_mut();
            hdr_ls.set_direction(layout_rust_proto::StackDirection::Horizontal);
            hdr_ls.set_justify_content(layout_rust_proto::CssJustifyContent::SpaceBetween);
            hdr_ls.set_align_items(layout_rust_proto::CssAlign::Center);
            set_code_header_style(&mut hdr_ls);
        }

        // 2. Segmented control / Tab list
        let mut header_children = header.children_mut();
        let mut tab_list = header_children.push_default();
        with_prefixed_id("ae_tab_list_", group_idx, |id| {
            init_node(&mut tab_list, id, NodeType::Stack, &[CLASS_SEGMENT]);
        });
        tab_list.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
        tab_list.set_a11y_role("tablist");

        let mut tab_list_children = tab_list.children_mut();
        for (idx, (label, _lang, _code)) in tab_group.iter().enumerate() {
            let is_first = idx == 0;
            let mut btn = tab_list_children.push_default();
            with_prefixed_id2("ae_tab_btn_", group_idx, idx, |id| {
                init_node(&mut btn, id, NodeType::Button, &["ae-doc-tab-btn"]);
            });
            btn.set_text_value(label);
            btn.set_a11y_role("tab");
            btn.set_a11y_selected(is_first);
            btn.set_variant(if is_first {
                ComponentVariant::Secondary
            } else {
                ComponentVariant::Ghost
            });

            push_tap_set_string_state(&mut btn, group_id, label);
            push_tab_group_selection_bindings_mut(&mut btn, group_id, tab_group, idx);
        }

        // Per-tab copy icon button in the header bar (visible for the active tab)
        for (idx, (_label, _lang, code)) in tab_group.iter().enumerate() {
            let mut copy_btn = header_children.push_default();
            with_prefixed_id2("ae_tab_copy_", group_idx, idx, |btn_id| {
                with_prefixed_id2("copy_tab_", group_idx, idx, |copied_key| {
                    init_copy_icon_button(&mut copy_btn, btn_id, code, copied_key);
                });
            });
            crate::doc_shell::push_tab_active_binding(
                &mut copy_btn,
                "conditional_render",
                group_id,
                tab_group,
                idx,
            );
        }
    }

    // 3. Code panels for each tab
    for (idx, (_label, lang, code)) in tab_group.iter().enumerate() {
        let lang_class = format!("language-{lang}");
        let mut panel = card_children.push_default();
        with_prefixed_id2("ae_tab_panel_", group_idx, idx, |id| {
            init_node(&mut panel, id, NodeType::Stack, &[CLASS_TABPANEL]);
        });
        panel.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
        panel.layout_style_mut().set_gap(dp(6.0));
        panel.set_a11y_role("tabpanel");
        crate::doc_shell::push_tab_active_binding(
            &mut panel,
            "conditional_render",
            group_id,
            tab_group,
            idx,
        );

        if lang.eq_ignore_ascii_case("props") || lang.eq_ignore_ascii_case("api-props") {
            let entries = parse_props_block(code);
            if !entries.is_empty() {
                let prefix = format!("tab_props_{group_idx}_{idx}_");
                let mut seq = NodeIdSeq::new(prefix.as_bytes());
                init_prop_rows(&mut panel, &entries, "", &mut seq);
                continue;
            }
        }

        let mut panel_children = panel.children_mut();
        {
            let mut pre_node = panel_children.push_default();
            with_prefixed_id2("ae_tab_pre_", group_idx, idx, |id| {
                init_semantic_text_node(
                    &mut pre_node,
                    id,
                    code,
                    SemanticTag::Pre,
                    &["ae-doc-pre", &lang_class],
                );
            });
            populate_syntax_highlight_runs(&mut pre_node, lang, code);
            let mut pre_ls = pre_node.layout_style_mut();
            pre_ls.set_layout_direction(LayoutDirection::Ltr);
            pre_ls.text_style_mut().set_font_family("monospace");
            pre_ls.text_style_mut().set_font_size(dp(13.0));
            pre_ls.text_style_mut().set_line_height(dp(20.0));
            set_insets(&mut pre_ls.padding_mut(), SPACE_MD, SPACE_LG, SPACE_MD, SPACE_LG);
            pre_ls.background_color_mut().set_token_key(TOKEN_SURFACE_VARIANT);
        }
    }
}

/// Builds a 100% pure Protobuf `UINode` tree for a tabbed code block group using
/// cross-platform `CommandType::SetState`, `StateBinding` (`conditional_render` +
/// `background`/`opacity`), and `CommandType::Clipboard` — with zero `html_passthrough` and zero
/// DOM scripts.
pub fn create_pure_tab_group_node(
    tab_group: &[(String, String, String)],
    group_idx: usize,
) -> UINode {
    let mut card = UINode::new();
    init_pure_tab_group_node(&mut card.as_mut(), tab_group, group_idx);
    card
}

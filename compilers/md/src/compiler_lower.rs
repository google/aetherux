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

//! Lowering Markdown events into `UINode` containers.

use super::*;

/// Fast check for whether `preprocessed_body` contains any H2 or H3 headings (`P-1`).
/// Allows `assemble_declarative_doc_screen_into_root` to reserve the mobile TOC slot at
/// child index 2 of `main_article` before lowering the Markdown body in-place into `#content`.
pub(super) fn will_have_toc_headings(preprocessed_body: &str) -> bool {
    if !preprocessed_body.contains("##") && !preprocessed_body.contains("---") {
        return false;
    }
    let mut in_fence: Option<(u8, usize)> = None;
    let mut saw_ambiguous = false;
    for line in preprocessed_body.lines() {
        let trimmed = line.trim_start_matches(' ');
        let indent = line.len() - trimmed.len();
        if let Some((fence_byte, fence_len)) = in_fence {
            if indent < 4 && trimmed.as_bytes().first() == Some(&fence_byte) {
                let count = trimmed.bytes().take_while(|&b| b == fence_byte).count();
                if count >= fence_len && trimmed[count..].trim().is_empty() {
                    in_fence = None;
                }
            }
            continue;
        }
        if indent < 4 {
            if trimmed.starts_with("```") {
                let count = trimmed.bytes().take_while(|&b| b == b'`').count();
                in_fence = Some((b'`', count));
                continue;
            }
            if trimmed.starts_with("~~~") {
                let count = trimmed.bytes().take_while(|&b| b == b'~').count();
                in_fence = Some((b'~', count));
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("## ").or_else(|| trimmed.strip_prefix("### "))
            {
                let clean = rest.trim().trim_end_matches('#').trim();
                if !clean.is_empty() {
                    return true;
                }
            }
        }
        if trimmed.contains("##") || trimmed.starts_with("---") {
            saw_ambiguous = true;
        }
    }
    if !saw_ambiguous {
        return false;
    }
    Parser::new_ext(preprocessed_body, markdown_options()).any(|ev| {
        matches!(ev, Event::Start(Tag::Heading(HeadingLevel::H2 | HeadingLevel::H3, _, _)))
    })
}

/// Single-pass AST lowering and metadata/TOC extraction from Markdown content.
pub fn convert_markdown_to_uinodes_single_pass(
    body: &str,
    mount_route: &str,
    meta: &mut DocMetadata,
) -> Vec<UINode> {
    let mut sink = DiagnosticSink::new();
    convert_markdown_to_uinodes_single_pass_with_sink(
        body,
        mount_route,
        "document.md",
        meta,
        &mut sink,
    )
}

/// Single-pass AST lowering and metadata/TOC extraction from Markdown content with diagnostics.
pub fn convert_markdown_to_uinodes_single_pass_with_sink(
    body: &str,
    mount_route: &str,
    file_path: &str,
    meta: &mut DocMetadata,
    sink: &mut DiagnosticSink,
) -> Vec<UINode> {
    let (preprocessed_body, tab_groups) = extract_markdown_tab_blocks_cow(body);
    let mut container = UINode::new();
    let mut node_id_seq = NodeIdSeq::new(mount_route.as_bytes());
    lower_markdown_into_container(
        &preprocessed_body,
        &tab_groups,
        mount_route,
        file_path,
        meta,
        sink,
        true,
        &mut container.as_mut(),
        &mut node_id_seq,
    );
    ensure_all_node_ids(container.as_mut(), &mut node_id_seq);
    container.children().iter().map(|v| v.to_owned()).collect()
}

/// Single-arena in-place Markdown AST lowering directly into `article_root` (`#content`).
#[allow(clippy::too_many_arguments)]
pub(super) fn lower_markdown_into_container(
    preprocessed_body: &str,
    tab_groups: &[Vec<(String, String, String)>],
    mount_route: &str,
    file_path: &str,
    meta: &mut DocMetadata,
    sink: &mut DiagnosticSink,
    include_body_text: bool,
    article_root: &mut UINodeMut<'_>,
    mut node_id_seq: &mut NodeIdSeq<'_>,
) {
    let base_mount: Cow<'_, str> = if mount_route.ends_with('/') {
        Cow::Borrowed(mount_route)
    } else {
        Cow::Owned(format!("{mount_route}/"))
    };
    let mut line_index: Option<LineIndex> = None;

    let parser = Parser::new_ext(preprocessed_body, markdown_options());
    let mut iter = parser.into_offset_iter().peekable();

    let mut footnote_nodes: Vec<UINode> = Vec::new();
    let mut open_path: Vec<usize> = Vec::with_capacity(16);
    let mut open_tags: Vec<SemanticTag> = Vec::with_capacity(16);
    let mut deferred: Option<(UINode, usize)> = None;
    let mut container_depth: usize = 0;

    let mut slug_alloc = SlugAllocator::new();
    let mut in_heading: Option<(HeadingLevel, u8, Option<String>)> = None;
    let mut heading_text = String::new();
    let mut is_first_h1 = true;

    let mut body_tokens = String::new();
    let mut coalesced_text = String::new();

    let mut in_code_block: Option<(FenceInfo, usize)> = None;
    let mut code_block_text = String::new();

    let mut in_image: Option<(String, String, String, usize)> = None;

    let mut table_alignments: Vec<Alignment> = Vec::new();
    let mut current_table_col: usize = 0;
    let mut pending_tbody_id: Option<usize> = None;

    let mut inline_formatting_stack: Vec<InlineStyle> = Vec::with_capacity(8);
    let mut blockquote_frames: Vec<BlockquoteFrame> = Vec::new();

    let mut suppressed_containers: usize = 0;
    let mut depth_limit_reported = false;

    while let Some((event, event_range)) = iter.next() {
        if include_body_text {
            match &event {
                Event::Text(t) if !t.trim_start().starts_with(TAB_GROUP_SENTINEL_PREFIX) => {
                    body_tokens.push_str(t);
                    body_tokens.push(' ');
                }
                Event::Code(c) => {
                    body_tokens.push_str(c);
                    body_tokens.push(' ');
                }
                _ => {}
            }
        }

        // Depth guard.
        match &event {
            Event::Start(tag) if opens_container(tag) => {
                if container_depth >= MAX_NESTING_DEPTH {
                    if !depth_limit_reported {
                        depth_limit_reported = true;
                        sink.push(AetherDiagnostic::warning(
                            "AE3004".to_string(),
                            "Markdown nesting too deep".to_string(),
                            format!(
                                "This document nests block containers more than {MAX_NESTING_DEPTH} \
                                 deep. Content past that depth is flattened into its deepest \
                                 enclosing block rather than nested further, because renderers \
                                 walk the tree recursively."
                            ),
                            file_path.to_string(),
                        ));
                    }
                    suppressed_containers += 1;
                    continue;
                }
                container_depth += 1;
            }
            Event::End(tag) if opens_container(tag) => {
                if suppressed_containers > 0 {
                    suppressed_containers -= 1;
                    continue;
                }
                container_depth = container_depth.saturating_sub(1);
            }
            _ => {}
        }

        // Any non-paragraph block opening inside an unresolved blockquote means the
        // blockquote did not open with a `[!NOTE]` paragraph (`C-5`).
        if let Event::Start(
            Tag::BlockQuote | Tag::List(_) | Tag::Table(_) | Tag::CodeBlock(_) | Tag::Heading(..),
        ) = &event
        {
            if let Some(frame) = blockquote_frames.last_mut() {
                frame.marker_resolved = true;
            }
        }

        match event {
            // ==========================================
            // 0. Image alt text accumulation
            // ==========================================
            Event::Text(ref text) if in_image.is_some() => {
                if let Some((_, _, ref mut alt_buf, _)) = in_image {
                    alt_buf.push_str(text);
                }
            }
            Event::Code(ref code) if in_image.is_some() => {
                if let Some((_, _, ref mut alt_buf, _)) = in_image {
                    alt_buf.push_str(code);
                }
            }
            Event::SoftBreak | Event::HardBreak if in_image.is_some() => {
                if let Some((_, _, ref mut alt_buf, _)) = in_image {
                    if !alt_buf.is_empty() && !alt_buf.ends_with(' ') {
                        alt_buf.push(' ');
                    }
                }
            }

            // ==========================================
            // 1. Headings (# h1, ## h2, ### h3, etc.)
            // ==========================================
            Event::Start(Tag::Heading(level, explicit_id, _)) => {
                let lvl_num = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                };
                in_heading = Some((level, lvl_num, explicit_id.map(|s| s.to_string())));
                heading_text.clear();
                let sem_tag = heading_semantic_tag(lvl_num);
                if is_first_h1 && level == HeadingLevel::H1 && deferred.is_none() {
                    let h_node = create_semantic_node("", NodeType::Text, sem_tag, &[]);
                    deferred = Some((h_node, open_path.len()));
                } else {
                    let idx =
                        with_target_container(article_root, &mut deferred, &open_path, |parent| {
                            let idx = parent.children().len();
                            let prev_tag = if idx > 0 {
                                parent.children().get(idx - 1).map(|c| c.semantic_tag())
                            } else {
                                None
                            };
                            let mut children = parent.children_mut();
                            let mut h_node = children.push_default();
                            init_semantic_node(&mut h_node, "", NodeType::Text, sem_tag, &[]);
                            let mut ls = h_node.layout_style_mut();
                            if let Some(prev) = prev_tag {
                                match level {
                                    HeadingLevel::H1 | HeadingLevel::H2 => {
                                        ls.margin_mut().set_top(dp(SPACE_LG));
                                    }
                                    HeadingLevel::H3
                                        if !matches!(prev, SemanticTag::H1 | SemanticTag::H2) =>
                                    {
                                        ls.margin_mut().set_top(dp(SPACE_SM));
                                    }
                                    HeadingLevel::H4
                                        if !matches!(
                                            prev,
                                            SemanticTag::H1 | SemanticTag::H2 | SemanticTag::H3
                                        ) =>
                                    {
                                        ls.margin_mut().set_top(dp(SPACE_XS));
                                    }
                                    _ => {}
                                }
                            }
                            if level == HeadingLevel::H2 {
                                ls.padding_mut().set_bottom(dp(SPACE_SM));
                                set_rule(
                                    &mut ls.border_sides_mut().bottom_mut(),
                                    1.0,
                                    TOKEN_OUTLINE,
                                );
                            }
                            idx
                        });
                    open_path.push(idx);
                }
                open_tags.push(sem_tag);
            }
            Event::End(Tag::Heading(level, _, _)) => {
                if let Some((_, lvl_num, explicit_id)) = in_heading.take() {
                    open_tags.pop();
                    let clean_text = heading_text.trim().to_string();
                    let slug = slug_alloc.allocate(explicit_id.as_deref(), &clean_text);

                    if is_first_h1 && level == HeadingLevel::H1 {
                        is_first_h1 = false;
                        if deferred.as_ref().map_or(false, |(_, s)| *s == open_path.len()) {
                            deferred = None;
                        } else {
                            open_path.pop();
                        }
                        if meta.title.is_empty() {
                            meta.title = strip_bidi_isolates(&clean_text);
                        }
                        continue;
                    }
                    is_first_h1 = false;

                    if (lvl_num == 2 || lvl_num == 3) && !slug.is_empty() {
                        meta.headings.push(HeadingInfo {
                            level: lvl_num,
                            text: clean_text,
                            id: slug.clone(),
                        });
                    }

                    with_target_container(article_root, &mut deferred, &open_path, |h_node| {
                        h_node.set_id(&slug);
                        h_node.set_a11y_heading_level(lvl_num as i32);
                        if (lvl_num == 2 || lvl_num == 3)
                            && !slug.is_empty()
                            && !h_node.children().iter().any(|c| c.semantic_tag() == SemanticTag::A)
                        {
                            crate::doc_shell::push_tap_heading_anchor(h_node, &slug);
                        }
                    });
                    open_path.pop();
                }
            }

            // ==========================================
            // 2. Fenced Code Blocks (```rust, ```mermaid, etc.)
            // ==========================================
            Event::Start(Tag::CodeBlock(kind)) => {
                let fence = match kind {
                    CodeBlockKind::Fenced(ref info) => FenceInfo::parse(info.as_ref()),
                    CodeBlockKind::Indented => {
                        FenceInfo { lang: "plaintext".to_string(), ..FenceInfo::default() }
                    }
                };
                in_code_block = Some((fence, event_range.start));
                code_block_text.clear();
            }
            Event::Text(ref text) if in_code_block.is_some() => {
                code_block_text.push_str(text);
            }
            Event::End(Tag::CodeBlock(_)) => {
                if let Some((fence, block_offset)) = in_code_block.take() {
                    let code_str = code_block_text.trim_end();
                    with_target_container(article_root, &mut deferred, &open_path, |parent| {
                        let mut children = parent.children_mut();
                        let mut card = children.push_default();
                        if let Some((package, compiler)) =
                            crate::native_view_fences::fence_compiler(&fence.lang)
                        {
                            let prev_diag_len = sink.diagnostics.len();
                            init_native_view_fence_card(
                                &mut card,
                                package,
                                compiler,
                                &fence.lang,
                                code_str,
                                file_path,
                                &mut node_id_seq,
                                meta,
                                sink,
                            );
                            if sink.diagnostics.len() > prev_diag_len {
                                let span_len = event_range.end.saturating_sub(block_offset).max(1);
                                let span = line_index
                                    .get_or_insert_with(|| LineIndex::new(preprocessed_body))
                                    .resolve_span(block_offset, span_len);
                                for diag in &mut sink.diagnostics[prev_diag_len..] {
                                    if diag.span.line == 0 {
                                        diag.span = span.clone();
                                    }
                                }
                            }
                        } else if (fence.lang.eq_ignore_ascii_case("props")
                            || fence.lang.eq_ignore_ascii_case("api-props"))
                            && !parse_props_block(code_str).is_empty()
                        {
                            init_props_card(
                                &mut card,
                                &fence,
                                code_str,
                                &base_mount,
                                &mut node_id_seq,
                            );
                        } else {
                            init_code_card(&mut card, &fence, code_str, &mut node_id_seq, meta);
                        }
                    });
                }
            }

            // ==========================================
            // 3. Paragraphs (<p>)
            // ==========================================
            Event::Start(Tag::Paragraph) => {
                let defer_for_callout = deferred.is_none()
                    && blockquote_frames
                        .last()
                        .map_or(false, |f| !f.marker_resolved && open_path.len() == f.stack_index);
                if defer_for_callout {
                    let p_node = next_md_id(&mut node_id_seq, |id| {
                        create_semantic_node(id, NodeType::Text, SemanticTag::P, &[])
                    });
                    deferred = Some((p_node, open_path.len()));
                } else {
                    push_open_container(article_root, &mut deferred, &mut open_path, |p_node| {
                        next_md_id(&mut node_id_seq, |id| {
                            init_semantic_node(p_node, id, NodeType::Text, SemanticTag::P, &[]);
                        });
                    });
                }
                open_tags.push(SemanticTag::P);
            }
            Event::End(Tag::Paragraph) => {
                open_tags.pop();
                if deferred.as_ref().map_or(false, |(_, split_idx)| *split_idx == open_path.len()) {
                    let (mut p_node, _) = deferred.take().unwrap();
                    let mut callout: Option<(CalloutKind, Option<String>)> = None;
                    if let Some(frame) = blockquote_frames.last_mut() {
                        if !frame.marker_resolved && open_path.len() == frame.stack_index {
                            frame.marker_resolved = true;
                            callout = strip_callout_marker(&mut p_node);
                        }
                    }
                    if let Some((kind, custom_title)) = callout {
                        with_target_container(article_root, &mut deferred, &open_path, |quote| {
                            apply_callout_container_style_mut(quote, kind);
                            let mut children = quote.children_mut();
                            let mut hdr = children.push_default();
                            init_callout_header(
                                &mut hdr,
                                &mut node_id_seq,
                                kind,
                                custom_title.as_deref(),
                            );
                        });
                    }
                    if !p_node.text_value().is_empty() || !p_node.children().is_empty() {
                        with_target_container(article_root, &mut deferred, &open_path, |quote| {
                            quote.children_mut().push(p_node);
                        });
                    }
                } else {
                    open_path.pop();
                }
            }

            // ==========================================
            // 4. Blockquotes (<blockquote>) & Callouts
            // ==========================================
            Event::Start(Tag::BlockQuote) => {
                push_open_container(article_root, &mut deferred, &mut open_path, |bq_node| {
                    next_md_id(&mut node_id_seq, |id| {
                        init_semantic_node(
                            bq_node,
                            id,
                            NodeType::Stack,
                            SemanticTag::Blockquote,
                            &["ae-doc-card", "ae-doc-card-filled"],
                        );
                    });
                    let mut ls = bq_node.layout_style_mut();
                    ls.set_direction(layout_rust_proto::StackDirection::Vertical);
                    ls.set_gap(dp(SPACE_SM));
                    set_insets(&mut ls.padding_mut(), SPACE_MD, SPACE_LG, SPACE_MD, SPACE_LG);
                    set_radius_all(&mut ls.radius_mut(), SPACE_SM);
                    ls.background_color_mut().set_token_key(TOKEN_SURFACE_VARIANT);
                    set_rule(&mut ls.border_sides_mut().start_mut(), 3.0, TOKEN_OUTLINE);
                });
                blockquote_frames
                    .push(BlockquoteFrame { stack_index: open_path.len(), marker_resolved: false });
                open_tags.push(SemanticTag::Blockquote);
            }
            Event::End(Tag::BlockQuote) => {
                blockquote_frames.pop();
                open_tags.pop();
                open_path.pop();
            }

            // ==========================================
            // 5. Lists (<ul>, <ol>, <li>) & Task Lists
            // ==========================================
            Event::Start(Tag::List(start_num)) => {
                let is_ordered = start_num.is_some();
                let sem_tag = if is_ordered { SemanticTag::Ol } else { SemanticTag::Ul };
                push_open_container(article_root, &mut deferred, &mut open_path, |list_node| {
                    next_md_id(&mut node_id_seq, |id| {
                        init_semantic_node(list_node, id, NodeType::Stack, sem_tag, &[]);
                    });
                    list_node
                        .layout_style_mut()
                        .set_direction(layout_rust_proto::StackDirection::Vertical);
                    list_node.layout_style_mut().set_gap(dp(4.0));
                    list_node.set_a11y_role("list");

                    let mut marker = list_node.list_marker_mut();
                    if let Some(start) = start_num {
                        marker.set_style(ListMarkerStyle::Decimal);
                        marker.set_start(start as i32);
                    } else {
                        marker.set_style(ListMarkerStyle::Disc);
                    }
                });
                open_tags.push(sem_tag);
            }
            Event::End(Tag::List(_)) => {
                open_tags.pop();
                open_path.pop();
            }
            Event::Start(Tag::Item) => {
                push_open_container(article_root, &mut deferred, &mut open_path, |item_node| {
                    next_md_id(&mut node_id_seq, |id| {
                        init_semantic_node(item_node, id, NodeType::Box, SemanticTag::Li, &[]);
                    });
                    item_node.set_a11y_role("listitem");
                });
                open_tags.push(SemanticTag::Li);
            }
            Event::End(Tag::Item) => {
                open_tags.pop();
                open_path.pop();
            }
            Event::TaskListMarker(checked) => {
                if !open_path.is_empty() || deferred.is_some() {
                    with_target_container(article_root, &mut deferred, &open_path, |parent| {
                        if parent.semantic_tag() == SemanticTag::Li {
                            parent.set_type(NodeType::Stack);
                            {
                                let mut ls = parent.layout_style_mut();
                                ls.set_direction(layout_rust_proto::StackDirection::Horizontal);
                                ls.set_align_items(layout_rust_proto::CssAlign::Center);
                                ls.set_gap(dp(8.0));
                            }
                            parent.list_marker_mut().set_style(ListMarkerStyle::None);
                        }
                        let mut children = parent.children_mut();
                        let mut check_node = children.push_default();
                        next_md_id(&mut node_id_seq, |id| {
                            init_semantic_node(
                                &mut check_node,
                                id,
                                NodeType::Checkbox,
                                SemanticTag::Input,
                                &[],
                            );
                        });
                        check_node.set_checked(checked);
                        check_node.set_a11y_checked(checked);
                        check_node.set_disabled(true);
                        check_node.set_read_only(true);
                    });
                }
            }

            // ==========================================
            // 6. Tables (<table>, <thead>, <tbody>, <tr>, <th>, <td>)
            // ==========================================
            Event::Start(Tag::Table(alignments)) => {
                table_alignments = alignments;
                pending_tbody_id = None;
                push_open_container(article_root, &mut deferred, &mut open_path, |table_node| {
                    next_md_id(&mut node_id_seq, |id| {
                        init_semantic_node(
                            table_node,
                            id,
                            NodeType::Stack,
                            SemanticTag::Table,
                            &[],
                        );
                    });
                    table_node.set_tracking_type("Table");
                    table_node
                        .layout_style_mut()
                        .set_direction(layout_rust_proto::StackDirection::Vertical);
                    table_node.set_a11y_role("table");
                });
                open_tags.push(SemanticTag::Table);
            }
            Event::End(Tag::Table(_)) => {
                if open_tags.last() == Some(&SemanticTag::Tbody) {
                    open_tags.pop();
                    open_path.pop();
                }
                pending_tbody_id = None;
                table_alignments.clear();
                open_tags.pop();
                open_path.pop();
            }
            Event::Start(Tag::TableHead) => {
                current_table_col = 0;
                push_open_container(article_root, &mut deferred, &mut open_path, |thead_node| {
                    next_md_id(&mut node_id_seq, |id| {
                        init_semantic_node(
                            thead_node,
                            id,
                            NodeType::Stack,
                            SemanticTag::Thead,
                            &[],
                        );
                    });
                    thead_node
                        .layout_style_mut()
                        .set_direction(layout_rust_proto::StackDirection::Vertical);
                    thead_node.set_a11y_role("rowgroup");
                });
                open_tags.push(SemanticTag::Thead);

                push_open_container(article_root, &mut deferred, &mut open_path, |tr_node| {
                    next_md_id(&mut node_id_seq, |id| {
                        init_semantic_node(tr_node, id, NodeType::Stack, SemanticTag::Tr, &[]);
                    });
                    tr_node
                        .layout_style_mut()
                        .set_direction(layout_rust_proto::StackDirection::Horizontal);
                    tr_node.set_a11y_role("row");
                });
                open_tags.push(SemanticTag::Tr);
            }
            Event::End(Tag::TableHead) => {
                // Pop the header `Tr` and `Thead`
                if open_tags.last() == Some(&SemanticTag::Tr) {
                    open_tags.pop();
                    open_path.pop();
                }
                if open_tags.last() == Some(&SemanticTag::Thead) {
                    open_tags.pop();
                    open_path.pop();
                }
                // Reserve ID for synthesized `SemanticTag::Tbody` (created on first body TableRow)
                pending_tbody_id = Some(node_id_seq.reserve());
            }
            Event::Start(Tag::TableRow) => {
                current_table_col = 0;
                if open_tags.last() == Some(&SemanticTag::Table) {
                    let tbody_seq =
                        pending_tbody_id.take().unwrap_or_else(|| node_id_seq.reserve());
                    push_open_container(
                        article_root,
                        &mut deferred,
                        &mut open_path,
                        |tbody_node| {
                            node_id_seq.with_reserved(tbody_seq, |id| {
                                init_semantic_node(
                                    tbody_node,
                                    id,
                                    NodeType::Stack,
                                    SemanticTag::Tbody,
                                    &[],
                                );
                            });
                            tbody_node
                                .layout_style_mut()
                                .set_direction(layout_rust_proto::StackDirection::Vertical);
                            tbody_node.set_a11y_role("rowgroup");
                        },
                    );
                    open_tags.push(SemanticTag::Tbody);
                }
                push_open_container(article_root, &mut deferred, &mut open_path, |row_node| {
                    next_md_id(&mut node_id_seq, |id| {
                        init_semantic_node(row_node, id, NodeType::Stack, SemanticTag::Tr, &[]);
                    });
                    row_node
                        .layout_style_mut()
                        .set_direction(layout_rust_proto::StackDirection::Horizontal);
                    row_node.set_a11y_role("row");
                });
                open_tags.push(SemanticTag::Tr);
            }
            Event::End(Tag::TableRow) => {
                open_tags.pop();
                open_path.pop();
            }
            Event::Start(Tag::TableCell) => {
                let is_in_thead = open_tags.contains(&SemanticTag::Thead);
                let sem_tag = if is_in_thead { SemanticTag::Th } else { SemanticTag::Td };
                let align_opt = table_alignments.get(current_table_col).copied();
                current_table_col += 1;

                push_open_container(article_root, &mut deferred, &mut open_path, |cell_node| {
                    next_md_id(&mut node_id_seq, |id| {
                        init_semantic_node(
                            cell_node,
                            id,
                            NodeType::Text,
                            sem_tag,
                            &["ae-doc-table-cell"],
                        );
                    });
                    {
                        let mut ls = cell_node.layout_style_mut();
                        ls.set_flex_grow(1.0);
                        ls.text_style_mut().set_font_size(dp(14.0));
                        set_insets(&mut ls.padding_mut(), SPACE_SM, SPACE_MD, SPACE_SM, SPACE_MD);
                        if is_in_thead {
                            ls.text_style_mut().set_font_weight(600);
                            set_rule(&mut ls.border_sides_mut().bottom_mut(), 2.0, TOKEN_OUTLINE);
                        } else {
                            set_rule(&mut ls.border_sides_mut().bottom_mut(), 1.0, TOKEN_OUTLINE);
                        }
                        if let Some(align) = align_opt {
                            let align_str = match align {
                                Alignment::Left => Some(layout_rust_proto::CssTextAlign::Left),
                                Alignment::Center => Some(layout_rust_proto::CssTextAlign::Center),
                                Alignment::Right => Some(layout_rust_proto::CssTextAlign::Right),
                                Alignment::None => None,
                            };
                            if let Some(a) = align_str {
                                ls.text_style_mut().set_text_align(a);
                            }
                        }
                    }
                    if is_in_thead {
                        cell_node.set_a11y_role("columnheader");
                        cell_node.table_cell_mut().set_scope(TableHeaderScope::Col);
                    } else {
                        cell_node.set_a11y_role("cell");
                        let _ = cell_node.table_cell_mut();
                    }
                });
                open_tags.push(sem_tag);
            }
            Event::End(Tag::TableCell) => {
                open_tags.pop();
                open_path.pop();
            }

            // ==========================================
            // 7. Links ([text](url))
            // ==========================================
            Event::Start(Tag::Link(_, dest_url, title)) => {
                let raw_dest = dest_url.as_ref().trim();
                let has_open_container = !open_path.is_empty() || deferred.is_some();
                let idx =
                    with_target_container(article_root, &mut deferred, &open_path, |parent| {
                        if has_open_container {
                            normalize_parent_for_inline_child_mut(parent);
                        }
                        let idx = parent.children().len();
                        let mut children = parent.children_mut();
                        let mut link_node = children.push_default();
                        next_md_id(&mut node_id_seq, |id| {
                            init_semantic_node(
                                &mut link_node,
                                id,
                                NodeType::Text,
                                SemanticTag::A,
                                &["ae-doc-link"],
                            );
                        });
                        link_node.set_a11y_role("link");
                        if !title.is_empty() {
                            link_node.set_node_title(title.as_ref());
                        }
                        if let Some(anchor) = raw_dest.strip_prefix('#') {
                            link_node.set_url(raw_dest);
                            push_tap_scroll_into_view(&mut link_node, anchor);
                        } else {
                            let canonical_url = resolve_canonical_url(raw_dest, &base_mount);
                            link_node.set_url(&canonical_url);
                            let is_external = canonical_url.starts_with("http://")
                                || canonical_url.starts_with("https://");
                            if is_external {
                                link_node.set_target_context(TargetContext::New);
                                link_node.set_link_relations("noopener noreferrer");
                                link_node.set_a11y_hint("Opens in external browser");
                            } else {
                                push_tap_navigate(&mut link_node, &canonical_url);
                            }
                        }
                        idx
                    });
                open_path.push(idx);
                open_tags.push(SemanticTag::A);
            }
            Event::End(Tag::Link(_, _, _)) => {
                open_tags.pop();
                open_path.pop();
            }

            // ==========================================
            // 8. Images (![alt](url "title"))
            // ==========================================
            Event::Start(Tag::Image(_, dest_url, title)) => {
                in_image = Some((
                    dest_url.as_ref().to_string(),
                    title.as_ref().to_string(),
                    String::new(),
                    event_range.start,
                ));
            }
            Event::End(Tag::Image(_, _, _)) => {
                if let Some((dest_url, title, alt_buf, img_offset)) = in_image.take() {
                    let canonical_img = resolve_canonical_url(&dest_url, &base_mount);
                    if alt_buf.trim().is_empty() {
                        let span_len = event_range.end.saturating_sub(img_offset).max(1);
                        let span = line_index
                            .get_or_insert_with(|| LineIndex::new(preprocessed_body))
                            .resolve_span(img_offset, span_len);
                        sink.push(
                            AetherDiagnostic::warning(
                                "AE3005",
                                "Image Missing Alt Text",
                                &format!(
                                    "Markdown image '{}' has empty alt text (`![](...)`).",
                                    dest_url
                                ),
                                file_path,
                            )
                            .with_span(span)
                            .with_explanation(
                                "Images without descriptive alt text are inaccessible to screen \
                                 readers on Web, TalkBack, and VoiceOver.",
                            )
                            .with_suggested_fix(
                                "Provide concise alt text inside the brackets: `![Description](url)`.",
                            )
                            .with_doc_url("https://aether.dev/docs/transcoders/md/accessibility"),
                        );
                    }
                    let has_open_container = !open_path.is_empty() || deferred.is_some();
                    with_target_container(article_root, &mut deferred, &open_path, |parent| {
                        if has_open_container {
                            normalize_parent_for_inline_child_mut(parent);
                        }
                        let mut children = parent.children_mut();
                        let mut img_node = children.push_default();
                        next_md_id(&mut node_id_seq, |id| {
                            init_semantic_node(
                                &mut img_node,
                                id,
                                NodeType::Image,
                                SemanticTag::Img,
                                &["ae-image"],
                            );
                        });
                        img_node.set_url(&canonical_img);
                        img_node.set_loading_strategy(LoadingStrategy::Lazy);
                        let effective_alt =
                            if !alt_buf.trim().is_empty() { alt_buf.trim() } else { title.trim() };
                        if !effective_alt.is_empty() {
                            img_node.set_image_alt(effective_alt);
                            img_node.set_a11y_label(effective_alt);
                        }
                        if !title.trim().is_empty() {
                            img_node.set_node_title(title.trim());
                        }
                        // Exact-key O(1) cache lookup (`P-7`) with zero filesystem probes or String
                        // allocations.
                        if let Some(img_meta) =
                            aether_common::get_cached_image_metadata_exact(&canonical_img)
                        {
                            if img_meta.width > 0 {
                                img_node.set_image_width(img_meta.width as i32);
                            }
                            if img_meta.height > 0 {
                                img_node.set_image_height(img_meta.height as i32);
                            }
                            if img_meta.aspect_ratio > 0.0 {
                                img_node.layout_style_mut().set_aspect_ratio(img_meta.aspect_ratio);
                            }
                            if !img_meta.placeholder.is_empty() {
                                img_node.set_image_placeholder(&img_meta.placeholder);
                            }
                            if !img_meta.srcset.is_empty() {
                                img_node.set_image_srcset(&img_meta.srcset);
                            }
                        }
                    });
                }
            }

            // ==========================================
            // 9. Footnotes ([^1] and [^1]: definition)
            // ==========================================
            Event::FootnoteReference(ref label) => {
                let fn_id = format!("fn-{}", slugify(label.as_ref()));
                let has_open_container = !open_path.is_empty() || deferred.is_some();
                with_target_container(article_root, &mut deferred, &open_path, |parent| {
                    if has_open_container {
                        normalize_parent_for_inline_child_mut(parent);
                    }
                    let mut children = parent.children_mut();
                    let mut sup = children.push_default();
                    next_md_id(&mut node_id_seq, |id| {
                        init_semantic_node(&mut sup, id, NodeType::Text, SemanticTag::Sup, &[]);
                    });
                    let mut sup_children = sup.children_mut();
                    let mut link = sup_children.push_default();
                    next_md_id(&mut node_id_seq, |id| {
                        init_semantic_node(&mut link, id, NodeType::Text, SemanticTag::A, &[]);
                    });
                    link.set_text_value(&format!("[{}]", label.as_ref()));
                    link.set_url(&format!("#{fn_id}"));
                    link.set_a11y_role("link");
                    push_tap_scroll_into_view(&mut link, &fn_id);
                });
            }
            Event::Start(Tag::FootnoteDefinition(ref label)) => {
                let fn_id = format!("fn-{}", slugify(label.as_ref()));
                let mut fn_box = create_semantic_node(
                    &fn_id,
                    NodeType::Stack,
                    SemanticTag::Aside,
                    &["ae-footnote-item"],
                );
                fn_box
                    .layout_style_mut()
                    .set_direction(layout_rust_proto::StackDirection::Horizontal);
                fn_box.layout_style_mut().set_gap(dp(6.0));
                {
                    let mut fn_mut = fn_box.as_mut();
                    let mut fn_children = fn_mut.children_mut();
                    let mut badge = fn_children.push_default();
                    next_md_id(&mut node_id_seq, |id| {
                        init_semantic_text_node(
                            &mut badge,
                            id,
                            &format!("[{}]", label.as_ref()),
                            SemanticTag::Strong,
                            &["ae-form-label"],
                        );
                    });
                }
                deferred = Some((fn_box, open_path.len()));
                open_tags.push(SemanticTag::Aside);
            }
            Event::End(Tag::FootnoteDefinition(_)) => {
                open_tags.pop();
                if let Some((fn_box, _)) = deferred.take() {
                    footnote_nodes.push(fn_box);
                }
            }

            // ==========================================
            // 10. Inline Formatting (bold, italic, strike)
            // ==========================================
            Event::Start(Tag::Strong) => {
                inline_formatting_stack.push(InlineStyle::Strong);
            }
            Event::End(Tag::Strong) => {
                inline_formatting_stack.pop();
            }
            Event::Start(Tag::Emphasis) => {
                inline_formatting_stack.push(InlineStyle::Emphasis);
            }
            Event::End(Tag::Emphasis) => {
                inline_formatting_stack.pop();
            }
            Event::Start(Tag::Strikethrough) => {
                inline_formatting_stack.push(InlineStyle::Strikethrough);
            }
            Event::End(Tag::Strikethrough) => {
                inline_formatting_stack.pop();
            }

            // ==========================================
            // 11. Inline Text & Inline Code
            // ==========================================
            Event::Text(ref text) => {
                if in_code_block.is_none() {
                    if in_heading.is_some() {
                        heading_text.push_str(text);
                    }
                    let trimmed_text = text.trim();
                    if in_heading.is_none() {
                        if let Some(rest_idx) = trimmed_text.strip_prefix(TAB_GROUP_SENTINEL_PREFIX)
                        {
                            if let Ok(idx) = rest_idx.parse::<usize>() {
                                if idx < tab_groups.len() {
                                    let state_key = resolve_tab_group_storage_key(&tab_groups[idx]);
                                    if !meta.initial_state.iter().any(|(k, _)| k == &state_key) {
                                        if let Some((first_label, _, _)) = tab_groups[idx].first() {
                                            meta.initial_state
                                                .push((state_key.clone(), first_label.clone()));
                                        }
                                    }
                                    for (tab_idx, _) in tab_groups[idx].iter().enumerate() {
                                        meta.initial_state.push((
                                            format!("copy_tab_{idx}_{tab_idx}"),
                                            "false".to_string(),
                                        ));
                                    }
                                    if include_body_text {
                                        for (label, _, content) in &tab_groups[idx] {
                                            body_tokens.push_str(label);
                                            body_tokens.push(' ');
                                            body_tokens.push_str(content);
                                            body_tokens.push(' ');
                                        }
                                    }
                                    let has_open_p = open_tags.last() == Some(&SemanticTag::P);
                                    with_target_container(
                                        article_root,
                                        &mut deferred,
                                        &open_path,
                                        |target| {
                                            if has_open_p
                                                && target.children().is_empty()
                                                && target.text_value().is_empty()
                                            {
                                                init_pure_tab_group_node_with_state_key(
                                                    target,
                                                    &tab_groups[idx],
                                                    idx,
                                                    &state_key,
                                                );
                                            } else {
                                                let mut children = target.children_mut();
                                                let mut tab_card = children.push_default();
                                                init_pure_tab_group_node_with_state_key(
                                                    &mut tab_card,
                                                    &tab_groups[idx],
                                                    idx,
                                                    &state_key,
                                                );
                                            }
                                        },
                                    );
                                    continue;
                                }
                            }
                        }
                    }

                    // Coalesce consecutive Event::Text / Event::SoftBreak events (`P-3`)
                    // so multi-event text runs only allocate/copy into the UPB arena once.
                    let can_coalesce = matches!(
                        iter.peek(),
                        Some((Event::Text(t), _))
                            if !t.trim_start().starts_with(TAB_GROUP_SENTINEL_PREFIX)
                    ) || matches!(iter.peek(), Some((Event::SoftBreak, _)));

                    let text_slice: &str = if can_coalesce {
                        coalesced_text.clear();
                        coalesced_text.push_str(text.as_ref());
                        while let Some((next_ev, _)) = iter.peek() {
                            match next_ev {
                                Event::Text(t)
                                    if !t.trim_start().starts_with(TAB_GROUP_SENTINEL_PREFIX) =>
                                {
                                    let Some((Event::Text(t), _)) = iter.next() else {
                                        unreachable!()
                                    };
                                    if include_body_text {
                                        body_tokens.push_str(&t);
                                        body_tokens.push(' ');
                                    }
                                    if in_heading.is_some() {
                                        heading_text.push_str(&t);
                                    }
                                    coalesced_text.push_str(&t);
                                }
                                Event::SoftBreak => {
                                    let _ = iter.next();
                                    if in_heading.is_some() && !heading_text.ends_with(' ') {
                                        heading_text.push(' ');
                                    }
                                    if !coalesced_text.is_empty() && !coalesced_text.ends_with(' ')
                                    {
                                        coalesced_text.push(' ');
                                    }
                                }
                                _ => break,
                            }
                        }
                        &coalesced_text
                    } else {
                        text.as_ref()
                    };

                    let has_open_container = !open_path.is_empty() || deferred.is_some();
                    with_target_container(article_root, &mut deferred, &open_path, |parent| {
                        if has_open_container {
                            if inline_formatting_stack.is_empty()
                                && parent.children().is_empty()
                                && parent.r#type() == NodeType::Text
                            {
                                if parent.text_value().is_empty() {
                                    parent.set_text_value(text_slice);
                                } else {
                                    let mut val = parent.text_value().to_string();
                                    val.push_str(text_slice);
                                    parent.set_text_value(&val);
                                }
                            } else {
                                normalize_parent_for_inline_child_mut(parent);
                                let (expected_tag, expected_weight, expected_style) =
                                    inline_style_signature(&inline_formatting_stack);
                                let mut merged = false;
                                {
                                    let mut children = parent.children_mut();
                                    if let Some(mut last_child) = children.last_mut() {
                                        let same_tag_and_style = last_child.semantic_tag()
                                            == expected_tag
                                            && last_child.class_selectors().is_empty()
                                            && last_child.layout_style().text_style().font_weight()
                                                == expected_weight
                                            && last_child.layout_style().text_style().font_style()
                                                == expected_style;
                                        if same_tag_and_style
                                            && last_child.children().is_empty()
                                            && last_child.actions().is_empty()
                                        {
                                            let mut val = last_child.text_value().to_string();
                                            val.push_str(text_slice);
                                            last_child.set_text_value(&val);
                                            merged = true;
                                        }
                                    }
                                }
                                if !merged {
                                    let mut children = parent.children_mut();
                                    let mut text_span = children.push_default();
                                    next_md_id(&mut node_id_seq, |id| {
                                        init_inline_text(
                                            &mut text_span,
                                            id,
                                            text_slice,
                                            &inline_formatting_stack,
                                        );
                                    });
                                }
                            }
                        } else {
                            let mut children = parent.children_mut();
                            let mut text_node = children.push_default();
                            next_md_id(&mut node_id_seq, |id| {
                                init_inline_text(
                                    &mut text_node,
                                    id,
                                    text_slice,
                                    &inline_formatting_stack,
                                );
                            });
                        }
                    });
                }
            }
            Event::SoftBreak => {
                if in_code_block.is_none() {
                    if in_heading.is_some() && !heading_text.ends_with(' ') {
                        heading_text.push(' ');
                    }
                    if !open_path.is_empty() || deferred.is_some() {
                        with_target_container(article_root, &mut deferred, &open_path, |parent| {
                            if parent.children().is_empty() && parent.r#type() == NodeType::Text {
                                let existing = parent.text_value().to_str().unwrap_or("");
                                if !existing.is_empty() && !existing.ends_with(' ') {
                                    let mut val = existing.to_string();
                                    val.push(' ');
                                    parent.set_text_value(&val);
                                }
                            } else if parent.children().iter().last().is_some_and(|c| {
                                matches!(
                                    c.semantic_tag(),
                                    SemanticTag::Code | SemanticTag::Kbd | SemanticTag::Samp
                                )
                            }) {
                                // A line that ends in code: the break's space follows the code
                                // span rather than joining it. Inside, it widens the code's box
                                // on the far side from the next word, which in right-to-left
                                // text leaves the box touching that word.
                                let mut children = parent.children_mut();
                                let mut space = children.push_default();
                                next_md_id(&mut node_id_seq, |id| {
                                    init_inline_text(&mut space, id, " ", &inline_formatting_stack);
                                });
                            } else {
                                let mut children = parent.children_mut();
                                if let Some(mut last_child) = children.last_mut() {
                                    let existing = last_child.text_value().to_str().unwrap_or("");
                                    if !existing.is_empty() && !existing.ends_with(' ') {
                                        let mut val = existing.to_string();
                                        val.push(' ');
                                        last_child.set_text_value(&val);
                                    }
                                }
                            }
                        });
                    }
                }
            }
            Event::HardBreak => {
                if in_code_block.is_none() {
                    if in_heading.is_some() && !heading_text.ends_with(' ') {
                        heading_text.push(' ');
                    }
                    let has_open_container = !open_path.is_empty() || deferred.is_some();
                    with_target_container(article_root, &mut deferred, &open_path, |parent| {
                        if has_open_container {
                            normalize_parent_for_inline_child_mut(parent);
                        }
                        let mut children = parent.children_mut();
                        let mut br_node = children.push_default();
                        next_md_id(&mut node_id_seq, |id| {
                            init_semantic_node(
                                &mut br_node,
                                id,
                                NodeType::Text,
                                SemanticTag::Br,
                                &[],
                            );
                        });
                    });
                }
            }
            Event::Code(ref code) => {
                if in_code_block.is_none() {
                    if in_heading.is_some() {
                        push_isolated_code(&mut heading_text, code);
                    }
                    let has_open_container = !open_path.is_empty() || deferred.is_some();
                    inline_formatting_stack.push(InlineStyle::Code);
                    with_target_container(article_root, &mut deferred, &open_path, |parent| {
                        if has_open_container {
                            normalize_parent_for_inline_child_mut(parent);
                        }
                        let mut children = parent.children_mut();
                        let mut code_span = children.push_default();
                        next_md_id(&mut node_id_seq, |id| {
                            init_inline_text(
                                &mut code_span,
                                id,
                                code.as_ref(),
                                &inline_formatting_stack,
                            );
                        });
                    });
                    inline_formatting_stack.pop();
                }
            }

            // ==========================================
            // 12. Thematic Break (---)
            // ==========================================
            Event::Rule => {
                // Suppress redundant horizontal rules immediately preceding an H1 or H2,
                // since H2 already renders its own bottom rule and top section margin.
                if matches!(
                    iter.peek(),
                    Some((Event::Start(Tag::Heading(HeadingLevel::H1 | HeadingLevel::H2, ..)), _))
                ) {
                    continue;
                }
                with_target_container(article_root, &mut deferred, &open_path, |parent| {
                    let mut children = parent.children_mut();
                    let mut hr_node = children.push_default();
                    next_md_id(&mut node_id_seq, |id| {
                        init_semantic_node(
                            &mut hr_node,
                            id,
                            NodeType::Box,
                            SemanticTag::Hr,
                            &[CLASS_BOX],
                        );
                    });
                    set_rule(
                        &mut hr_node.layout_style_mut().border_sides_mut().bottom_mut(),
                        1.0,
                        TOKEN_OUTLINE,
                    );
                    hr_node.set_a11y_role("separator");
                });
            }

            // ==========================================
            // 13. Embedded HTML tags (<kbd>, <details>, <summary>, etc.)
            // ==========================================
            Event::Html(ref html) => {
                for raw_line in html.lines() {
                    let trimmed = raw_line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    lower_inline_html_line(
                        trimmed,
                        &base_mount,
                        article_root,
                        &mut deferred,
                        &mut open_path,
                        &mut open_tags,
                        &mut inline_formatting_stack,
                        &mut node_id_seq,
                    );
                }
            }
        }
    }

    if !footnote_nodes.is_empty() {
        let fn_sec_id = slug_alloc.reserve("footnotes");
        let mut root_children = article_root.children_mut();
        let mut fn_section = root_children.push_default();
        init_semantic_node(
            &mut fn_section,
            &fn_sec_id,
            NodeType::Stack,
            SemanticTag::Section,
            &["ae-footnotes"],
        );
        fn_section.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
        fn_section.layout_style_mut().set_gap(dp(8.0));
        let mut sec_children = fn_section.children_mut();
        {
            let mut hr = sec_children.push_default();
            next_md_id(&mut node_id_seq, |id| {
                init_semantic_node(&mut hr, id, NodeType::Box, SemanticTag::Hr, &[CLASS_BOX]);
            });
            set_rule(
                &mut hr.layout_style_mut().border_sides_mut().bottom_mut(),
                1.0,
                TOKEN_OUTLINE,
            );
            hr.set_a11y_role("separator");
        }
        for fn_node in footnote_nodes {
            sec_children.push(fn_node);
        }
    }

    if include_body_text {
        meta.body_text = body_tokens.split_whitespace().collect::<Vec<_>>().join(" ");
    }
}

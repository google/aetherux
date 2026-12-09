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

//! Document metadata: titles, frontmatter and YAML scalars.

use super::*;

/// Extracts frontmatter, title, TOC headings and search body text using the exact
/// same preprocessor, `markdown_options()`, and [`SlugAllocator`] as the AST lowering walk,
/// without allocating a Protobuf `UINode` tree (`P-6`).
pub fn extract_markdown_metadata(content: &str) -> (DocMetadata, String) {
    let (mut meta, body) = extract_frontmatter_zero_copy(content);
    extract_markdown_metadata_from_body(body, &mut meta);
    (meta, body.to_string())
}

fn extract_markdown_metadata_from_body(body: &str, meta: &mut DocMetadata) {
    let (preprocessed_body, tab_groups) = extract_markdown_tab_blocks_cow(body);
    let parser = Parser::new_ext(&preprocessed_body, markdown_options());

    let mut slug_alloc = SlugAllocator::new();
    let mut in_heading: Option<(HeadingLevel, u8, Option<String>)> = None;
    let mut heading_text = String::new();
    let mut is_first_h1 = true;
    let mut in_code_block = false;
    let mut in_props_code_block = false;
    let mut props_code_buf = String::new();
    let mut in_image = false;
    let mut body_tokens = String::new();

    for event in parser {
        match &event {
            Event::Text(t) if !t.trim_start().starts_with(TAB_GROUP_SENTINEL_PREFIX) => {
                if in_props_code_block {
                    props_code_buf.push_str(t);
                } else {
                    body_tokens.push_str(t);
                    body_tokens.push(' ');
                    if in_code_block {
                        if let Some((_, sec_kw)) = meta.section_snippets.last_mut() {
                            sec_kw.push_str(t);
                            sec_kw.push(' ');
                        }
                    }
                }
            }
            Event::Code(c) => {
                body_tokens.push_str(c);
                body_tokens.push(' ');
            }
            _ => {}
        }

        match event {
            Event::Start(Tag::Image(..)) => {
                in_image = true;
            }
            Event::End(Tag::Image(..)) => {
                in_image = false;
            }
            Event::Text(_) | Event::Code(_) | Event::SoftBreak | Event::HardBreak if in_image => {}
            Event::Start(Tag::CodeBlock(ref kind)) => {
                in_code_block = true;
                if let CodeBlockKind::Fenced(info) = kind {
                    let fence = FenceInfo::parse(info);
                    if fence.lang.eq_ignore_ascii_case("props")
                        || fence.lang.eq_ignore_ascii_case("api-props")
                    {
                        in_props_code_block = true;
                        props_code_buf.clear();
                    }
                }
            }
            Event::End(Tag::CodeBlock(_)) => {
                in_code_block = false;
                if in_props_code_block {
                    in_props_code_block = false;
                    for entry in parse_props_block(&props_code_buf) {
                        body_tokens.push_str(&entry.name);
                        body_tokens.push(' ');
                        body_tokens.push_str(&entry.prop_type);
                        body_tokens.push(' ');
                        body_tokens.push_str(&entry.default_value);
                        body_tokens.push(' ');
                        body_tokens.push_str(&entry.description);
                        body_tokens.push(' ');
                        if let Some((sec_prose, sec_kw)) = meta.section_snippets.last_mut() {
                            sec_kw.push_str(&entry.name);
                            sec_kw.push(' ');
                            sec_kw.push_str(&entry.prop_type);
                            sec_kw.push(' ');
                            sec_kw.push_str(&entry.default_value);
                            sec_kw.push(' ');
                            sec_kw.push_str(&entry.description);
                            sec_kw.push(' ');
                            if sec_prose.len() < 240 && !entry.description.is_empty() {
                                sec_prose.push_str(&entry.description);
                                sec_prose.push(' ');
                            }
                        }
                    }
                    props_code_buf.clear();
                }
            }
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
            }
            Event::End(Tag::Heading(level, _, _)) => {
                if let Some((_, lvl_num, explicit_id)) = in_heading.take() {
                    let clean_text = heading_text.trim().to_string();
                    let slug = slug_alloc.allocate(explicit_id.as_deref(), &clean_text);
                    if is_first_h1 && level == HeadingLevel::H1 {
                        is_first_h1 = false;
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
                            id: slug,
                        });
                        meta.section_snippets.push((String::new(), String::new()));
                    } else if lvl_num >= 4 {
                        if let Some((_, sec_kw)) = meta.section_snippets.last_mut() {
                            sec_kw.push_str(&strip_bidi_isolates(&clean_text));
                            sec_kw.push(' ');
                        }
                    }
                }
            }
            Event::Text(ref text) if !in_code_block => {
                if in_heading.is_some() {
                    heading_text.push_str(text);
                } else if let Some(rest_idx) = text.trim().strip_prefix(TAB_GROUP_SENTINEL_PREFIX) {
                    if let Ok(idx) = rest_idx.parse::<usize>() {
                        if idx < tab_groups.len() {
                            let state_key = resolve_tab_group_storage_key(&tab_groups[idx]);
                            if !meta.initial_state.iter().any(|(k, _)| k == &state_key) {
                                if let Some((first_label, _, _)) = tab_groups[idx].first() {
                                    meta.initial_state.push((state_key, first_label.clone()));
                                }
                            }
                            for (tab_idx, _) in tab_groups[idx].iter().enumerate() {
                                meta.initial_state.push((
                                    format!("copy_tab_{idx}_{tab_idx}"),
                                    "false".to_string(),
                                ));
                            }
                            for (label, lang, content) in &tab_groups[idx] {
                                body_tokens.push_str(label);
                                body_tokens.push(' ');
                                if let Some((_, sec_kw)) = meta.section_snippets.last_mut() {
                                    sec_kw.push_str(label);
                                    sec_kw.push(' ');
                                }
                                if lang.eq_ignore_ascii_case("props")
                                    || lang.eq_ignore_ascii_case("api-props")
                                {
                                    for entry in parse_props_block(content) {
                                        body_tokens.push_str(&entry.name);
                                        body_tokens.push(' ');
                                        body_tokens.push_str(&entry.prop_type);
                                        body_tokens.push(' ');
                                        body_tokens.push_str(&entry.default_value);
                                        body_tokens.push(' ');
                                        body_tokens.push_str(&entry.description);
                                        body_tokens.push(' ');
                                        if let Some((sec_prose, sec_kw)) =
                                            meta.section_snippets.last_mut()
                                        {
                                            sec_kw.push_str(&entry.name);
                                            sec_kw.push(' ');
                                            sec_kw.push_str(&entry.prop_type);
                                            sec_kw.push(' ');
                                            sec_kw.push_str(&entry.default_value);
                                            sec_kw.push(' ');
                                            sec_kw.push_str(&entry.description);
                                            sec_kw.push(' ');
                                            if sec_prose.len() < 240
                                                && !entry.description.is_empty()
                                            {
                                                sec_prose.push_str(&entry.description);
                                                sec_prose.push(' ');
                                            }
                                        }
                                    }
                                } else {
                                    body_tokens.push_str(content);
                                    body_tokens.push(' ');
                                    if let Some((_, sec_kw)) = meta.section_snippets.last_mut() {
                                        sec_kw.push_str(content);
                                        sec_kw.push(' ');
                                    }
                                }
                            }
                        }
                    }
                } else if let Some((sec_prose, sec_kw)) = meta.section_snippets.last_mut() {
                    if sec_prose.len() < 240 {
                        sec_prose.push_str(text);
                    }
                    sec_kw.push_str(text);
                    sec_kw.push(' ');
                }
            }
            Event::Code(ref code) if !in_code_block => {
                if in_heading.is_some() {
                    push_isolated_code(&mut heading_text, code);
                } else if let Some((sec_prose, sec_kw)) = meta.section_snippets.last_mut() {
                    if sec_prose.len() < 240 {
                        push_isolated_code(sec_prose, code);
                    }
                    sec_kw.push_str(code);
                    sec_kw.push(' ');
                }
            }
            Event::SoftBreak | Event::HardBreak if !in_code_block => {
                if in_heading.is_some() && !heading_text.ends_with(' ') {
                    heading_text.push(' ');
                } else if let Some((sec_prose, _)) = meta.section_snippets.last_mut() {
                    if sec_prose.len() < 240 && !sec_prose.ends_with(' ') {
                        sec_prose.push(' ');
                    }
                }
            }
            Event::End(Tag::Paragraph | Tag::Item | Tag::TableCell | Tag::BlockQuote)
                if !in_code_block =>
            {
                if let Some((sec_prose, _)) = meta.section_snippets.last_mut() {
                    if sec_prose.len() < 240 && !sec_prose.ends_with(' ') {
                        sec_prose.push(' ');
                    }
                }
            }
            _ => {}
        }
    }

    for (sec_prose, sec_kw) in &mut meta.section_snippets {
        *sec_prose = truncate_search_snippet(sec_prose, 120);
        *sec_kw = sec_kw.split_whitespace().collect::<Vec<_>>().join(" ");
    }

    // If an H2 section heading is immediately followed by an H3 subheading without
    // introductory prose in between, inherit the first non-empty H3 subsection's snippet.
    for i in 0..meta.headings.len() {
        if meta.headings[i].level == 2
            && meta.section_snippets.get(i).map_or(false, |(p, _)| p.is_empty())
        {
            for j in (i + 1)..meta.headings.len() {
                if meta.headings[j].level <= 2 {
                    break;
                }
                if let Some((child_prose, _)) = meta.section_snippets.get(j) {
                    if !child_prose.is_empty() {
                        let inherited = child_prose.clone();
                        meta.section_snippets[i].0 = inherited;
                        break;
                    }
                }
            }
        }
    }

    meta.body_text = body_tokens.split_whitespace().collect::<Vec<_>>().join(" ");
}

pub fn extract_markdown_title(md_content: &str) -> String {
    let (mut meta, body) = extract_frontmatter_zero_copy(md_content);
    if !meta.title.is_empty() {
        return meta.title;
    }
    extract_markdown_metadata_from_body(body, &mut meta);
    meta.title
}

// ---------------------------------------------------------------------------
// Typed styling vocabulary (In-Place Arena Mutators)
// ---------------------------------------------------------------------------

/// Finds the byte offset of a line-anchored closing `---` YAML frontmatter fence within
/// `after_open`.
fn find_closing_frontmatter_fence(after_open: &str) -> Option<(usize, usize)> {
    let mut byte_offset = 0;
    for line in after_open.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed == "---" || trimmed == "..." {
            return Some((byte_offset, line.len()));
        }
        byte_offset += line.len();
    }
    None
}

/// Parses a YAML scalar (`"quoted"`, `'quoted'`, or unquoted with optional trailing `# comment`),
/// handling escaped quotes (`\"`, `\'`, `''`) and preserving internal quotes (`C-1`).
fn parse_yaml_scalar(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        let mut out = String::with_capacity(rest.len());
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                if let Some(next_c) = chars.next() {
                    match next_c {
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        'r' => out.push('\r'),
                        other => out.push(other),
                    }
                }
            } else if c == '"' {
                return out;
            } else {
                out.push(c);
            }
        }
        return out;
    }
    if let Some(rest) = trimmed.strip_prefix('\'') {
        let mut out = String::with_capacity(rest.len());
        let mut chars = rest.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\'' {
                if chars.peek() == Some(&'\'') {
                    let _ = chars.next();
                    out.push('\'');
                } else {
                    return out;
                }
            } else {
                out.push(c);
            }
        }
        return out;
    }
    // Unquoted scalar: strip trailing `# comment` when preceded by whitespace.
    let bytes = trimmed.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'#' && (i == 0 || bytes[i - 1] == b' ' || bytes[i - 1] == b'\t') {
            return trimmed[..i].trim().to_string();
        }
    }
    trimmed.to_string()
}

/// A frontmatter value written as an unquoted JSON array or object
/// (`[1, 2]`, `{"a": [true]}`, optionally followed by a `# comment`), as the
/// JSON it spells. A quoted value is a string whatever it contains, and
/// anything that is not a JSON array or object is `None` and stays a scalar.
fn structured_yaml_value(raw: &str) -> Option<Value> {
    let trimmed = raw.trim();
    if !(trimmed.starts_with('[') || trimmed.starts_with('{')) {
        return None;
    }
    let parse = |text: &str| match serde_json::from_str::<Value>(text) {
        Ok(v @ (Value::Array(_) | Value::Object(_))) => Some(v),
        _ => None,
    };
    parse(trimmed).or_else(|| parse(&parse_yaml_scalar(trimmed)))
}

/// Parses a YAML inline array (`[a, "b, c", 'd']`) into a vector of unquoted scalars (`C-1`).
fn parse_yaml_inline_array(raw: &str) -> Vec<String> {
    let mut trimmed = raw.trim();
    // Strip trailing `# comment` outside brackets if present.
    if let Some(close_bracket) = trimmed.rfind(']') {
        trimmed = &trimmed[..=close_bracket];
    }
    let inner =
        trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')).unwrap_or(trimmed).trim();
    if inner.is_empty() {
        return Vec::new();
    }
    let mut items = Vec::new();
    let mut current = String::new();
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    for c in inner.chars() {
        if escaped {
            current.push(c);
            escaped = false;
            continue;
        }
        if c == '\\' && in_quote == Some('"') {
            current.push(c);
            escaped = true;
            continue;
        }
        if let Some(q) = in_quote {
            if c == q {
                in_quote = None;
            }
            current.push(c);
        } else if c == '"' || c == '\'' {
            in_quote = Some(c);
            current.push(c);
        } else if c == ',' {
            let parsed = parse_yaml_scalar(&current);
            if !parsed.is_empty() {
                items.push(parsed);
            }
            current.clear();
        } else {
            current.push(c);
        }
    }
    let parsed = parse_yaml_scalar(&current);
    if !parsed.is_empty() {
        items.push(parsed);
    }
    items
}

/// Extracts YAML frontmatter without extra Markdown parsing runs.
pub fn extract_frontmatter_zero_copy(content: &str) -> (DocMetadata, &str) {
    let mut sink = DiagnosticSink::new();
    extract_frontmatter_with_sink(content, "document.md", &mut sink)
}

/// Extracts YAML frontmatter with diagnostic validation (UTF-8 BOM-aware, comment-safe,
/// line-anchored, lazy `LineIndex`).
pub fn extract_frontmatter_with_sink<'a>(
    content: &'a str,
    file_path: &str,
    sink: &mut DiagnosticSink,
) -> (DocMetadata, &'a str) {
    let mut meta = DocMetadata::default();
    let clean_content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut body = clean_content;

    let first_line_end = clean_content.find('\n').map(|i| i + 1).unwrap_or(clean_content.len());
    let first_line_trimmed = clean_content[..first_line_end].trim_end_matches(['\r', '\n']);

    if first_line_trimmed == "---" {
        let after_open = &clean_content[first_line_end..];
        if let Some((end_fm_rel, fence_len)) = find_closing_frontmatter_fence(after_open) {
            let fm_str = &after_open[..end_fm_rel];
            body = after_open[end_fm_rel + fence_len..].trim_start();
            let mut line_index: Option<LineIndex> = None;
            let mut in_tags_list = false;

            for line in fm_str.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    continue;
                }
                if in_tags_list {
                    if let Some(tag_item) =
                        trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix('-'))
                    {
                        let clean_tag = parse_yaml_scalar(tag_item);
                        if !clean_tag.is_empty() {
                            meta.tags.push(clean_tag);
                        }
                        continue;
                    } else {
                        in_tags_list = false;
                    }
                }
                if let Some(rest) = trimmed.strip_prefix("title:") {
                    meta.title = parse_yaml_scalar(rest);
                } else if let Some(rest) = trimmed.strip_prefix("sidebar_title:") {
                    meta.sidebar_title = parse_yaml_scalar(rest);
                } else if let Some(rest) = trimmed.strip_prefix("nav_title:") {
                    meta.sidebar_title = parse_yaml_scalar(rest);
                } else if let Some(rest) = trimmed.strip_prefix("description:") {
                    meta.description = parse_yaml_scalar(rest);
                } else if let Some(rest) = trimmed.strip_prefix("layout:") {
                    meta.layout = parse_yaml_scalar(rest);
                } else if let Some(rest) = trimmed.strip_prefix("lang:") {
                    meta.lang = parse_yaml_scalar(rest);
                } else if let Some(rest) = trimmed.strip_prefix("dir:") {
                    meta.dir = parse_yaml_scalar(rest);
                } else if let Some(rest) = trimmed.strip_prefix("tags:") {
                    let scalar_check = parse_yaml_scalar(rest);
                    if scalar_check.is_empty() || scalar_check == "[]" {
                        if scalar_check.is_empty() {
                            in_tags_list = true;
                        }
                    } else {
                        meta.tags = parse_yaml_inline_array(rest);
                    }
                } else if let Some(state_rest) = trimmed.strip_prefix("state.") {
                    if let Some((key, val)) = state_rest.split_once(':') {
                        let clean_key = key.trim();
                        if !clean_key.is_empty() {
                            // The last line for a key wins, whichever form
                            // it takes.
                            meta.initial_state.retain(|(k, _)| k != clean_key);
                            meta.structured_state.retain(|(k, _)| k != clean_key);
                            match structured_yaml_value(val) {
                                Some(json) => {
                                    meta.structured_state.push((clean_key.to_string(), json))
                                }
                                None => meta
                                    .initial_state
                                    .push((clean_key.to_string(), parse_yaml_scalar(val))),
                            }
                        }
                    }
                } else if !trimmed.contains(':') {
                    let offset = line.as_ptr() as usize - content.as_ptr() as usize;
                    let span = line_index
                        .get_or_insert_with(|| LineIndex::new(content))
                        .resolve_span(offset, line.len());
                    sink.push(
                        AetherDiagnostic::fatal(
                            "AE3001",
                            "Markdown Frontmatter Syntax Error",
                            &format!(
                                "Invalid YAML frontmatter line '{}': missing ':' key-value separator.",
                                trimmed
                            ),
                            file_path,
                        )
                        .with_span(span)
                        .with_explanation(
                            "YAML frontmatter must contain valid key-value pairs delimited by ':'.",
                        )
                        .with_suggested_fix("Format line as 'key: value'.")
                        .with_doc_url("https://aether.dev/docs/transcoders/md/frontmatter"),
                    );
                }
            }
        } else {
            let line_index = LineIndex::new(content);
            let span = line_index.resolve_span(0, 3);
            sink.push(
                AetherDiagnostic::fatal(
                    "AE3001",
                    "Unclosed Markdown Frontmatter",
                    "Markdown frontmatter starts with '---' but is never closed with a matching '---'.",
                    file_path,
                )
                .with_span(span)
                .with_explanation("YAML frontmatter blocks must be terminated with '---'.")
                .with_suggested_fix("Add a closing '---' before markdown content starts.")
                .with_doc_url("https://aether.dev/docs/transcoders/md/frontmatter"),
            );
        }
    }
    (meta, body)
}

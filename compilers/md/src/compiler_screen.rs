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

//! Building Markdown screens and `llms.txt`.

use super::*;

/// Everything the `build_markdown_screen_*` entry points vary by.
#[derive(Clone, Copy, Default)]
pub struct ScreenBuildOptions<'a> {
    /// Source path, used for diagnostics and as a fallback screen id.
    pub current_file: Option<&'a str>,
    /// Canonical route; wins over `current_file` for the screen id.
    pub current_route: Option<&'a str>,
    /// Navigation built once for the whole corpus and shared across pages.
    pub sidebar: Option<&'a crate::doc_shell::ImmutableDocSidebar>,
    pub docs_manifest: Option<&'a DocsManifest>,
    pub app_name: &'a str,
    pub markdown_mounts: &'a [Value],
    /// Localized shell labels, untranslated banner and content language (`P5`).
    pub chrome: Option<&'a crate::doc_shell::DocChrome>,
}

impl<'a> ScreenBuildOptions<'a> {
    /// The mount this document hangs off, defaulting to `/docs`.
    pub(super) fn mount_route(&self) -> &str {
        if let Some(manifest) = self.docs_manifest {
            if !manifest.mount_route.is_empty() {
                return &manifest.mount_route;
            }
            return "/docs";
        }
        if let Some(mount) = self.markdown_mounts.first() {
            return mount.get("route").and_then(|r| r.as_str()).unwrap_or("/docs");
        }
        "/docs"
    }
}

/// Compiles one Markdown document into a pure Protobuf `UIScreen` on a single `upb_Arena` (`P-1`).
pub fn build_markdown_screen(
    md_content: &str,
    opts: ScreenBuildOptions<'_>,
    sink: &mut DiagnosticSink,
) -> (UIScreen, String) {
    let file_path = opts.current_file.unwrap_or("document.md");
    let (mut meta, body) = extract_frontmatter_with_sink(md_content, file_path, sink);
    let bannered_body;
    let body = match opts.chrome.and_then(|c| c.untranslated_banner.as_deref()) {
        Some(banner) if !banner.trim().is_empty() => {
            bannered_body = format!("> [!NOTE]\n> {}\n\n{}", banner.trim(), body);
            bannered_body.as_str()
        }
        _ => body,
    };
    if meta.lang.trim().is_empty() {
        if let Some(lang) = opts.chrome.and_then(|c| c.content_lang.as_deref()) {
            meta.lang = lang.to_string();
        }
    }
    let _chrome_guard = crate::doc_shell::DocChromeGuard::install(opts.chrome, &meta.lang);
    let mount_route = opts.mount_route();
    let (preprocessed_body, tab_groups) = extract_markdown_tab_blocks_cow(body);
    let reserve_mobile_toc = will_have_toc_headings(&preprocessed_body);

    let mut screen = UIScreen::new();
    let resolved_screen_id: Cow<'_, str> = if let Some(cr) = opts.current_route {
        Cow::Borrowed(cr)
    } else if let Some(cf) = opts.current_file {
        Cow::Owned(resolve_mount_route(cf, opts.markdown_mounts))
    } else {
        Cow::Borrowed(mount_route)
    };

    // 1 & 2. Construct the declarative documentation shell AND lower the Markdown AST
    // directly in-place on `screen.root_mut()`'s single `upb_Arena` (`P-1`).
    {
        let mut node_id_seq = NodeIdSeq::new(resolved_screen_id.as_bytes());
        let mut root_mut = screen.root_mut();
        crate::doc_shell::assemble_declarative_doc_screen_into_root(
            &mut root_mut,
            &mut meta,
            reserve_mobile_toc,
            opts.current_file,
            opts.current_route,
            opts.sidebar,
            opts.docs_manifest,
            opts.app_name,
            opts.markdown_mounts,
            |article_container, meta_ref| {
                lower_markdown_into_container(
                    &preprocessed_body,
                    &tab_groups,
                    mount_route,
                    file_path,
                    meta_ref,
                    sink,
                    false,
                    article_container,
                    &mut node_id_seq,
                );
            },
        );
        ensure_all_node_ids(root_mut, &mut node_id_seq);
    }

    let title =
        if meta.title.is_empty() { "Aether Documentation".to_string() } else { meta.title.clone() };

    // 3. Populate top-level UIScreen metadata and initial state in-place.
    if opts.current_route.is_some() || opts.current_file.is_some() {
        screen.set_screen_id(resolved_screen_id.as_ref());
    }
    screen.set_title(&title);
    if !meta.description.is_empty() {
        screen.set_description(&meta.description);
    }
    if !meta.lang.is_empty() {
        if let Some(canonical) = aether_common::locale_direction::canonicalize_tag(&meta.lang) {
            screen.set_language_tag(&canonical);
        }
    }
    let dir_trimmed = meta.dir.trim();
    if dir_trimmed.eq_ignore_ascii_case("ltr") {
        screen.set_layout_direction(layout_rust_proto::LayoutDirection::Ltr);
    } else if dir_trimmed.eq_ignore_ascii_case("rtl") {
        screen.set_layout_direction(layout_rust_proto::LayoutDirection::Rtl);
    } else if dir_trimmed.eq_ignore_ascii_case("auto") {
        screen.set_layout_direction(layout_rust_proto::LayoutDirection::Auto);
    }
    for (key, default) in crate::doc_shell::doc_shell_initial_state() {
        let mut lit = layout_rust_proto::LiteralValue::new();
        match default {
            crate::doc_shell::ShellStateDefault::Bool(b) => lit.set_bool_value(b),
            crate::doc_shell::ShellStateDefault::Text(t) => lit.set_string_value(t),
        }
        screen.initial_state_mut().insert(key, lit);
    }
    // Before the scalar seeds, so a key the body mints (`storage.ae_doc_*`) still
    // wins over a frontmatter line of the same name, as it does for scalars.
    for (k, v) in &meta.structured_state {
        screen
            .initial_state_mut()
            .insert(k.as_str(), aether_literal_json::json_to_literal_value(v));
    }
    for (k, v) in &meta.initial_state {
        let mut lit = layout_rust_proto::LiteralValue::new();
        let is_string_key = k.starts_with("storage.ae_doc_")
            || k.starts_with("tab_group_")
            || k.starts_with("mermaid_tab_")
            || k.starts_with("tab_")
            || k.starts_with("copy_");
        if !is_string_key && v == "true" {
            lit.set_bool_value(true);
        } else if !is_string_key && v == "false" {
            lit.set_bool_value(false);
        } else {
            lit.set_string_value(v.as_str());
        }
        screen.initial_state_mut().insert(k.as_str(), lit);
    }

    // 4. Attach the declarative Resource backing the search modal in-place.
    let mut index_url = format!("{}/search_index.json", mount_route.trim_end_matches('/'));
    if let Some(url) = opts.chrome.and_then(|c| c.search_index_url.as_deref()) {
        index_url = url.to_string();
    } else if let Some(chrome) = opts.chrome {
        let locale = chrome.locale.trim();
        if !locale.is_empty() && locale.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            index_url.push_str("?lang=");
            index_url.push_str(locale);
        }
    }
    let mut resources = screen.resources_mut();
    let mut res = resources.push_default();
    res.set_id(crate::doc_shell::SEARCH_INDEX_STATE_KEY);
    res.set_fetch_url(&index_url);
    res.set_stale_time_ms(crate::doc_shell::SEARCH_INDEX_STALE_TIME_MS);
    res.set_persist_mode(layout_rust_proto::PersistStorageMode::PersistKeyValue);

    (screen, title)
}

/// Builds a pure Protobuf `UIScreen` with a prebuilt sidebar, discarding diagnostics.
pub fn build_markdown_screen_pure_pb_with_sidebar(
    md_content: &str,
    current_file: Option<&str>,
    current_route: Option<&str>,
    sidebar: Option<&crate::doc_shell::ImmutableDocSidebar>,
    docs_manifest: Option<&DocsManifest>,
    app_name: &str,
    markdown_mounts: &[Value],
) -> (UIScreen, String) {
    let mut sink = DiagnosticSink::new();
    build_markdown_screen(
        md_content,
        ScreenBuildOptions {
            current_file,
            current_route,
            sidebar,
            docs_manifest,
            app_name,
            markdown_mounts,
            chrome: None,
        },
        &mut sink,
    )
}

/// Builds a 100% pure Protobuf UIScreen for a given Markdown document.
pub fn build_markdown_screen_pure_pb(
    md_content: &str,
    current_file: Option<&str>,
    current_route: Option<&str>,
    docs_manifest: Option<&DocsManifest>,
    app_name: &str,
    markdown_mounts: &[Value],
) -> (UIScreen, String) {
    build_markdown_screen_pure_pb_with_sidebar(
        md_content,
        current_file,
        current_route,
        None,
        docs_manifest,
        app_name,
        markdown_mounts,
    )
}

/// Builds a 100% pure Protobuf UIScreen and measures compilation latency in microseconds.
pub fn build_markdown_screen_pure_pb_timed(
    md_content: &str,
    current_file: Option<&str>,
    current_route: Option<&str>,
    docs_manifest: Option<&DocsManifest>,
    app_name: &str,
    markdown_mounts: &[Value],
) -> (UIScreen, String, u64) {
    let start = std::time::Instant::now();
    let (screen, title) = build_markdown_screen_pure_pb(
        md_content,
        current_file,
        current_route,
        docs_manifest,
        app_name,
        markdown_mounts,
    );
    let elapsed_us = start.elapsed().as_micros() as u64;
    (screen, title, elapsed_us)
}

/// Builds a 100% pure Protobuf UIScreen with diagnostic reporting to `sink`.
pub fn build_markdown_screen_pure_pb_with_sink(
    md_content: &str,
    current_file: Option<&str>,
    current_route: Option<&str>,
    docs_manifest: Option<&DocsManifest>,
    app_name: &str,
    markdown_mounts: &[Value],
    sink: &mut DiagnosticSink,
) -> (UIScreen, String) {
    build_markdown_screen(
        md_content,
        ScreenBuildOptions {
            current_file,
            current_route,
            // A caller that wants diagnostics can now also pass a prebuilt
            // sidebar through `build_markdown_screen` directly; this legacy
            // signature has no parameter for one, so it keeps the historical
            // `None`.
            sidebar: None,
            docs_manifest,
            app_name,
            markdown_mounts,
            chrome: None,
        },
        sink,
    )
}

/// Formats a `DocsManifest` into a standard `llms.txt` Markdown index pointing
/// AI coding agents and crawlers to each page's `?format=md` endpoint.
pub fn format_llms_txt(manifest: &DocsManifest) -> String {
    format_llms_txt_for_locale(manifest, None)
}

/// Formats a `DocsManifest` into a `llms.txt` Markdown index, optionally
/// prefixing page routes with a non-default locale tag (e.g. `Some("es")`).
pub fn format_llms_txt_for_locale(manifest: &DocsManifest, locale_prefix: Option<&str>) -> String {
    let mut out = String::new();
    let product = if !manifest.product_name.is_empty() {
        manifest.product_name.as_str()
    } else if !manifest.app_name.is_empty() {
        manifest.app_name.as_str()
    } else {
        "Aether"
    };
    out.push_str(&format!("# {product} Documentation\n\n"));
    out.push_str(
        "> Append `?format=md` or send `Accept: text/markdown` to any documentation URL to fetch its raw Markdown source.\n",
    );

    let prefix_route = |route: &str| -> String {
        let clean = if route.starts_with('/') { route.to_string() } else { format!("/{route}") };
        match locale_prefix
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.eq_ignore_ascii_case("en"))
        {
            Some(loc) if clean != format!("/{loc}") && !clean.starts_with(&format!("/{loc}/")) => {
                if clean == "/" {
                    format!("/{loc}")
                } else {
                    format!("/{loc}{clean}")
                }
            }
            _ => clean,
        }
    };

    if !manifest.categories.is_empty() {
        for cat in &manifest.categories {
            out.push_str(&format!("\n## {}\n\n", cat.category));
            for item in &cat.items {
                if item.route.is_empty() {
                    continue;
                }
                let url = prefix_route(&item.route);
                let item_desc = item.description.trim();
                let desc = if !item_desc.is_empty() {
                    item_desc
                } else {
                    manifest
                        .search_index
                        .iter()
                        .find(|s| s.route == item.route && !s.route.contains('#'))
                        .map(|s| s.description.trim())
                        .unwrap_or("")
                };
                if !desc.is_empty() {
                    out.push_str(&format!("- [{}]({}?format=md): {}\n", item.title, url, desc));
                } else {
                    out.push_str(&format!("- [{}]({}?format=md)\n", item.title, url));
                }
            }
        }
    } else {
        out.push('\n');
        for item in &manifest.search_index {
            if item.route.is_empty() || item.route.contains('#') {
                continue;
            }
            let url = prefix_route(&item.route);
            let desc = item.description.trim();
            if !desc.is_empty() {
                out.push_str(&format!("- [{}]({}?format=md): {}\n", item.title, url, desc));
            } else {
                out.push_str(&format!("- [{}]({}?format=md)\n", item.title, url));
            }
        }
    }
    out
}

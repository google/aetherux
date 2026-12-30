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

use super::*;

#[test]
fn test_seo_meta_tags_with_site_url() {
    let artifacts = CanonicalLayoutArtifacts {
        route: "/jsx/01_layout_fundamentals".to_string(),
        lfh: "lfh123".to_string(),
        page_title: "Layout Fundamentals".to_string(),
        shell_root_html: "<div>Root</div>".to_string(),
        description: Some("Overview of fundamental layout system in Aether".to_string()),
        og_image: Some("/images/custom-og.png".to_string()),
        ..Default::default()
    };

    let tags = format_seo_meta_tags(&artifacts, Some("https://aetherux.dev"));
    assert!(tags.contains(
        r#"<link rel="canonical" href="https://aetherux.dev/jsx/01_layout_fundamentals">"#
    ));
    assert!(tags.contains(
        r#"<meta property="og:url" content="https://aetherux.dev/jsx/01_layout_fundamentals">"#
    ));
    assert!(tags.contains(
        r#"<meta property="og:image" content="https://aetherux.dev/images/custom-og.png">"#
    ));
    assert!(tags.contains(r#"<meta name="twitter:card" content="summary_large_image">"#));
}

#[test]
fn web_template_round_trips_page_tags_and_route_scripts() {
    let artifacts = CanonicalLayoutArtifacts {
        route: "/jsx/a".to_string(),
        shell_root_html: "<main id=\"ae-root\"><!--ae-s:s1:count-->0<!--/ae-s:s1--></main>"
            .to_string(),
        state_slots: vec![HtmlSlot {
            start: 39,
            end: 40,
            state_key: "count".to_string(),
            kind: HtmlSlotKind::TextBody,
        }],
        offline_tag: "<script id=\"o\" type=\"application/json\">\"eager\"</script>".to_string(),
        resources_tag: "<script id=\"r\" type=\"application/json\">[]</script>".to_string(),
        lfh_manifest_tag: "<script id=\"m\" type=\"application/json\">{}</script>".to_string(),
        route_scripts: crate::html::route_scripts::RouteScripts {
            page_js: "window.a = 1;".to_string(),
            page_hash: "0000000a".to_string(),
            sandbox_js: Some("globalThis.__ae_sandbox_register({});".to_string()),
            sandbox_hash: Some("0000000b".to_string()),
        },
        route_style_urls: vec!["/extra.css".to_string()],
        description: Some("desc".to_string()),
        og_image: Some("/og.png".to_string()),
        canonical: Some("https://example.com/a".to_string()),
        script_urls: Some(vec!["/extra.js".to_string()]),
        embedded: true,
        prefetch: Some("viewport".to_string()),
        node_count: 42,
        tree_depth: 6,
        ..Default::default()
    };
    let back = CanonicalLayoutArtifacts::from_proto_web_template(
        &artifacts.to_proto_web_template(),
        Some("/jsx/a"),
    );
    assert_eq!(back.offline_tag, artifacts.offline_tag);
    assert_eq!(back.resources_tag, artifacts.resources_tag);
    assert_eq!(back.lfh_manifest_tag, artifacts.lfh_manifest_tag);
    assert_eq!(back.route_scripts, artifacts.route_scripts);
    assert_eq!(back.state_slots, artifacts.state_slots);
    assert_eq!(back.route_style_urls, artifacts.route_style_urls);
    assert_eq!(back.description, artifacts.description);
    assert_eq!(back.og_image, artifacts.og_image);
    assert_eq!(back.canonical, artifacts.canonical);
    assert_eq!(back.script_urls, artifacts.script_urls);
    assert_eq!(back.embedded, artifacts.embedded);
    assert_eq!(back.prefetch, artifacts.prefetch);
    assert_eq!(back.node_count, 42);
    assert_eq!(back.tree_depth, 6);
    assert_eq!(
        back.render_shell_root_with_state(&serde_json::json!({"count": 99})).as_ref(),
        "<main id=\"ae-root\"><!--ae-s:s1:count-->99<!--/ae-s:s1--></main>"
    );

    let none = CanonicalLayoutArtifacts::from_proto_web_template(
        &CanonicalLayoutArtifacts::default().to_proto_web_template(),
        None,
    );
    assert_eq!(none.route_scripts, crate::html::route_scripts::RouteScripts::default());
    assert!(none.state_slots.is_empty());
}

#[test]
fn test_format_aether_root_merging() {
    // When content is already <main className="...">
    let content = r#"<main class="tutorial-screen-container"><p>Content</p></main>"#;
    let root = format_aether_root(content, Some("/jsx/01_layout"));
    assert_eq!(
        root,
        r#"<main id="ae-root" ae-route="/jsx/01_layout" class="ae-screen tutorial-screen-container"><p>Content</p></main>"#
    );
    // Ensure no nested <main><main>
    assert_eq!(root.matches("<main").count(), 1);

    // When content is <div ...>
    let div_content = r#"<div class="box"><p>Content</p></div>"#;
    let div_root = format_aether_root(div_content, Some("/jsx/01_layout"));
    assert_eq!(
        div_root,
        r#"<main id="ae-root" class="ae-screen" ae-route="/jsx/01_layout"><div class="box"><p>Content</p></div></main>"#
    );
}

#[test]
fn test_format_aether_embedded_root() {
    let content = r#"<main class="tutorial-screen-container"><p>Content</p></main>"#;
    let embedded = format_aether_embedded_root(content, Some("/widgets/ticker"));
    assert_eq!(
        embedded,
        r#"<div class="ae-layout-root ae-embed tutorial-screen-container" data-ae-route="/widgets/ticker"><p>Content</p></div>"#
    );
    assert_eq!(embedded.matches("<main").count(), 0);
}

/// `route`, `platform` and `scale` are request parameters. The route is
/// attribute-escaped; the platform must be one class token and the scale
/// one CSS number, or they take their defaults.
#[test]
fn request_parameters_cannot_break_out_of_root_attributes() {
    let hostile_route = r#"/x" onmouseover="alert(1)"#;
    let root = format_aether_root("<div>c</div>", Some(hostile_route));
    assert!(root.contains(r#"ae-route="/x&quot; onmouseover=&quot;alert(1)""#), "{root}");
    assert!(!root.contains(r#"" onmouseover=""#), "{root}");
    let merged = format_aether_root(r#"<div id="ae-root">c</div>"#, Some(hostile_route));
    assert!(merged.contains(r#"ae-route="/x&quot; onmouseover=&quot;alert(1)""#), "{merged}");
    assert!(!merged.contains(r#"" onmouseover=""#), "{merged}");
    let embedded = format_aether_embedded_root("<div>c</div>", Some(hostile_route));
    assert!(
        embedded.contains(r#"data-ae-route="/x&quot; onmouseover=&quot;alert(1)""#),
        "{embedded}"
    );

    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.shell_root_html = r#"<div id="ae-root">c</div>"#.to_string();
    artifacts.page_title = "T".to_string();
    artifacts.route = "/t".to_string();
    // The `<html …>` start tag is the only place these two land; the
    // bootstrap script legitimately mentions `platform-` as a string.
    let html_tag = |platform: Option<&str>, scale: Option<&str>| {
        let page = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
            &artifacts, "", "h", "{}", None, true, None, platform, scale, None, None, false, None,
            None, None, None, false,
        )
        .0;
        let start = page.find("<html ").expect("html start tag");
        let end = start + page[start..].find('>').expect("html start tag close") + 1;
        page[start..end].to_string()
    };
    const DEFAULT: &str = r#"<html lang="en" dir="ltr" class="" style="--sys-font-scale: 1.0;">"#;
    assert_eq!(
        html_tag(Some("ios"), Some("1.25")),
        r#"<html lang="en" dir="ltr" class="platform-ios" style="--sys-font-scale: 1.25;">"#
    );
    assert_eq!(html_tag(None, None), DEFAULT);
    assert_eq!(
        html_tag(Some(r#"ios" onmouseover="alert(1)"#), Some("1;background:url(x)")),
        DEFAULT
    );
    assert_eq!(html_tag(Some("ios web"), Some("1.2.3")), DEFAULT);
    assert_eq!(html_tag(Some("<b>"), Some("1e3")), DEFAULT);
    assert_eq!(html_tag(None, Some("NaN")), DEFAULT);
    assert_eq!(html_tag(None, Some("inf")), DEFAULT);
    assert_eq!(
        html_tag(Some("web_2"), Some("-2")),
        r#"<html lang="en" dir="ltr" class="platform-web_2" style="--sys-font-scale: -2;">"#
    );
    assert_eq!(
        html_tag(None, Some(".5")),
        r#"<html lang="en" dir="ltr" class="" style="--sys-font-scale: .5;">"#
    );
}

/// Import-map entries are configuration, but they sit inside a `<script>`
/// element, so they are written as JSON string literals with `<` escaped.
#[test]
fn importmap_entries_are_json_quoted() {
    let artifacts = CanonicalLayoutArtifacts::default();
    let mut plugins = std::collections::BTreeMap::new();
    let mut imports = std::collections::BTreeMap::new();
    imports.insert(
        "lib\"x".to_string(),
        "https://cdn.example/</script><script>alert(1)</script>".to_string(),
    );
    plugins.insert(
        "p".to_string(),
        PluginDetails {
            load: "lazy".to_string(),
            preload: "never".to_string(),
            imports,
            hash: None,
        },
    );
    let tags = format_plugins_head_tags(&artifacts, &plugins);
    assert!(
        tags.contains(
            r#""lib\"x":"https://cdn.example/\u003c/script>\u003cscript>alert(1)\u003c/script>""#
        ),
        "{tags}"
    );
    assert!(!tags.contains("</script><script>"), "{tags}");
    assert!(tags.contains(r#""aether/plugins/p":"/_aether/scripts/plugins/p.js""#), "{tags}");
}

#[test]
fn test_format_style_tag_with_strategy_and_dict() {
    use crate::css::StyleInlineStrategy;

    // 1. Cold with CSS content (cold load): inlines <style> and emits <link rel="preload">
    let tag_cold = format_style_tag_with_strategy(
        "body { background: white; }",
        "abcdef12",
        StyleInlineStrategy::Cold,
        true,
    );
    assert!(tag_cold.contains(r#"<style id="__AE_INLINE_STYLES__""#));
    assert!(tag_cold.contains(r#"<link id="__AE_STYLES__" rel="preload""#));
    assert!(tag_cold.contains(r#"<link rel="compression-dictionary""#));

    // 2. Cold with empty CSS content (warm load): emits <link rel="stylesheet">, no <style>
    let tag_cold_warm =
        format_style_tag_with_strategy("", "abcdef12", StyleInlineStrategy::Cold, true);
    assert!(!tag_cold_warm.contains("<style"));
    assert!(tag_cold_warm.contains(r#"<link id="__AE_STYLES__" rel="stylesheet""#));
    assert!(tag_cold_warm.contains(r#"<link rel="compression-dictionary""#));

    // 3. Always: inlines <style>, strictly omits <link id="__AE_STYLES__">
    let tag_always = format_style_tag_with_strategy(
        "body { background: white; }",
        "abcdef12",
        StyleInlineStrategy::Always,
        false,
    );
    assert!(tag_always.contains(r#"<style id="__AE_INLINE_STYLES__""#));
    assert!(!tag_always.contains(r#"id="__AE_STYLES__""#));
    assert!(!tag_always.contains(r#"rel="preload""#));
    assert!(!tag_always.contains(r#"rel="stylesheet""#));
    assert!(!tag_always.contains("compression-dictionary"));

    // 4. Never: emits <link rel="stylesheet"> only, strictly suppresses <style> and <link
    //    rel="preload">
    let tag_never = format_style_tag_with_strategy(
        "body { background: white; }",
        "abcdef12",
        StyleInlineStrategy::Never,
        true,
    );
    assert!(!tag_never.contains("<style"));
    assert!(!tag_never.contains(r#"rel="preload""#));
    assert!(tag_never.contains(r#"<link id="__AE_STYLES__" rel="stylesheet""#));
    assert!(tag_never.contains(r#"<link rel="compression-dictionary""#));
}

#[test]
fn test_format_seo_meta_tags_with_web_head_config() {
    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.page_title = "Test Page".to_string();
    artifacts.description = Some("Test description".to_string());
    artifacts.og_image = Some("/images/test-og.png".to_string());
    artifacts.route = "/test".to_string();

    // All enabled
    let all_enabled = WebHeadConfig::default();
    let tags_all =
        format_seo_meta_tags_with_config(&artifacts, Some("https://example.com"), &all_enabled);
    assert!(tags_all.contains(r#"<meta property="og:title""#));
    assert!(tags_all.contains(r#"<meta property="og:description""#));
    assert!(tags_all.contains(r#"<meta property="og:image""#));
    assert!(tags_all.contains(r#"<meta name="twitter:card""#));
    assert!(tags_all.contains(r#"<link rel="canonical""#));

    // Minimal Search preset: everything false
    let minimal_head = WebHeadConfig {
        open_graph: false,
        twitter: false,
        canonical: false,
        favicons: false,
        plugins: Default::default(),
        ..Default::default()
    };
    let tags_min =
        format_seo_meta_tags_with_config(&artifacts, Some("https://example.com"), &minimal_head);
    assert!(!tags_min.contains("og:"));
    assert!(!tags_min.contains("twitter:"));
    assert!(!tags_min.contains("canonical"));
    // Standard meta description is preserved
    assert!(tags_min.contains(r#"<meta name="description" content="Test description">"#));
}

#[test]
fn test_build_aether_html_chunks_with_custom_head_and_styles() {
    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.shell_root_html = r#"<div id="ae-root">Search content</div>"#.to_string();
    artifacts.page_title = "Search Results".to_string();
    artifacts.description = Some("Search results".to_string());
    artifacts.route = "/search".to_string();
    artifacts.is_trusted = true;

    let fw_styles = crate::css::FrameworkStylesConfig {
        color_scheme: false,
        reset: false,
        tokens: false,
        base: true,
        components: false,
        inline: crate::css::StyleInlineStrategy::Always,
        docs: None,
    };
    let web_head = WebHeadConfig {
        open_graph: false,
        twitter: false,
        canonical: false,
        favicons: false,
        plugins: Default::default(),
        ..Default::default()
    };

    let (chunk1, _chunk2_engine, _deferred, _chunk2_tail) =
        build_aether_html_chunks_from_artifacts_with_bridge_and_config(
            &artifacts,
            "body { margin: 0; }",
            "search123",
            "{}",
            None,
            true,
            None,
            None,
            None,
            None,
            None,
            false,
            None,
            None,
            Some(&fw_styles),
            Some(&web_head),
            false, // compression_dictionary = false
        );

    // Verify minimal head
    assert!(!chunk1.contains("favicon"));
    assert!(!chunk1.contains("og:"));
    assert!(!chunk1.contains("twitter:"));
    assert!(!chunk1.contains("canonical"));
    assert!(!chunk1.contains("compression-dictionary"));
    assert!(!chunk1.contains("window.__AE_DEFAULT_THEME__")); // color_scheme false -> no
                                                              // bootstrap script
    assert!(!chunk1.contains("prefers-color-scheme"));

    // Verify Always inlined CSS and no external link
    assert!(chunk1.contains(r#"<style id="__AE_INLINE_STYLES__""#));
    assert!(!chunk1.contains(r#"id="__AE_STYLES__""#));
    assert!(!chunk1.contains(r#"rel="stylesheet""#));
    // No head bootstrap script, so no `__ae_page_start` to time from.
    assert!(!chunk1.contains("__ae_render_ms"), "{chunk1}");
    assert!(!chunk1.contains(render_ms_csp_hash()), "{chunk1}");
}

#[test]
fn test_render_timer_follows_the_head_bootstrap_script() {
    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.shell_root_html = r#"<div id="ae-root">Content</div>"#.to_string();
    artifacts.route = "/".to_string();
    let (chunk1, _, _, _) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
        &artifacts, "", "h", "{}", None, true, None, None, None, None, None, false, None, None,
        None, None, false,
    );
    assert!(chunk1.contains("window.__ae_page_start"), "{chunk1}");
    assert!(chunk1.contains(RENDER_MS_TAG), "{chunk1}");
    assert!(chunk1.contains(render_ms_csp_hash()), "{chunk1}");
    assert_eq!(RENDER_MS_TAG, format!("<script>{RENDER_MS_JS}</script>"));
}

#[test]
fn test_route_inline_css_does_not_reuse_the_app_style_sheet_id() {
    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.shell_root_html = r#"<div id="ae-root">Content</div>"#.to_string();
    artifacts.route = "/".to_string();
    artifacts.inlined_css = ".route { color: red; }".to_string();
    let fw = crate::css::FrameworkStylesConfig {
        inline: crate::css::StyleInlineStrategy::Always,
        ..Default::default()
    };
    let (chunk1, _, _, _) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
        &artifacts,
        ".app { color: blue; }",
        "h",
        "{}",
        None,
        true,
        None,
        None,
        None,
        None,
        None,
        false,
        None,
        None,
        Some(&fw),
        None,
        false,
    );
    assert_eq!(chunk1.matches(r#"id="__AE_INLINE_STYLES__""#).count(), 1, "{chunk1}");
    assert!(chunk1.contains("<style>\n.route { color: red; }\n  </style>"), "{chunk1}");
}

#[test]
fn test_untrusted_route_suppresses_companion_script_urls() {
    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.shell_root_html = r#"<main id="ae-root">Guest</main>"#.to_string();
    artifacts.route = "/guest".to_string();
    artifacts.script_urls = Some(vec!["/_aether/scripts/routes/trusted.js".to_string()]);
    artifacts.is_trusted = false;

    let (_, chunk2_untrusted, _, _) =
        build_aether_html_chunks_from_artifacts_with_bridge_and_config(
            &artifacts, "", "h", "{}", None, true, None, None, None, None, None, false, None, None,
            None, None, false,
        );
    assert!(
        !chunk2_untrusted.contains("/_aether/scripts/routes/trusted.js"),
        "untrusted SSR chunk2 must not emit companion script_urls: {chunk2_untrusted}"
    );

    artifacts.is_trusted = true;
    let (_, chunk2_trusted, _, _) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
        &artifacts, "", "h", "{}", None, true, None, None, None, None, None, false, None, None,
        None, None, false,
    );
    assert!(
        chunk2_trusted.contains(r#"<script src="/_aether/scripts/routes/trusted.js"></script>"#),
        "trusted SSR chunk2 must emit companion script_urls: {chunk2_trusted}"
    );
}

#[test]
fn test_inline_style_blocks_escape_closing_style_tags_and_route_style_urls() {
    assert_eq!(escape_inline_style("body { color: red; }"), "body { color: red; }");
    assert_eq!(
        escape_inline_style(".x { content: '</style><script>alert(1)</STYLE>'; }"),
        r".x { content: '<\/style><script>alert(1)<\/STYLE>'; }"
    );
    assert_eq!(escape_inline_style("</style"), r"<\/style");
    assert_eq!(escape_inline_style(r"<\/style>"), r"<\/style>");

    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.shell_root_html = r#"<main id="ae-root">Hi</main>"#.to_string();
    artifacts.route = "/guest".to_string();
    artifacts.inlined_css = "body{}</style><script src=\"/trusted.js\"></script>".to_string();
    artifacts.route_style_urls = vec![r#"/_aether/styles/bad"><script>.css"#.to_string()];

    let fw = crate::css::FrameworkStylesConfig {
        inline: crate::css::StyleInlineStrategy::Always,
        ..Default::default()
    };
    let (chunk1_full, _, _, _) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
        &artifacts,
        ".app{}</STYLE>",
        "h",
        "{}",
        None,
        true,
        None,
        None,
        None,
        None,
        None,
        false,
        None,
        None,
        Some(&fw),
        None,
        false,
    );
    assert!(!chunk1_full.contains("</style><script"), "{chunk1_full}");
    assert!(!chunk1_full.contains("</STYLE>"), "{chunk1_full}");
    assert!(chunk1_full.contains(r"<\/style><script"), "{chunk1_full}");
    assert!(chunk1_full.contains(r".app{}<\/STYLE>"), "{chunk1_full}");
    assert!(
        chunk1_full.contains(r#"href="/_aether/styles/bad&quot;&gt;&lt;script&gt;.css""#),
        "{chunk1_full}"
    );

    let (chunk1_frag, _, _, _) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
        &artifacts, "", "h", "{}", None, false, None, None, None, None, None, false, None, None,
        None, None, false,
    );
    assert!(!chunk1_frag.contains("</style><script"), "{chunk1_frag}");
    assert!(chunk1_frag.contains(r"<\/style><script"), "{chunk1_frag}");
}

#[test]
fn test_icon_links_name_only_served_icons() {
    assert_eq!(
        IconAssets::ALL.link_tags(),
        "  <link rel=\"icon\" href=\"/favicon.svg\" type=\"image/svg+xml\">\n  <link rel=\"alternate icon\" href=\"/favicon.ico\">\n  <link rel=\"apple-touch-icon\" sizes=\"180x180\" href=\"/apple-touch-icon.png\">\n"
    );
    assert_eq!(IconAssets::default().link_tags(), "");
    assert_eq!(
        IconAssets { ico: true, ..Default::default() }.link_tags(),
        "  <link rel=\"icon\" href=\"/favicon.ico\">\n"
    );

    let dir = std::env::temp_dir().join(format!("ae_icons_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(IconAssets::detect(&dir), IconAssets::default());
    std::fs::write(dir.join("favicon.svg"), "<svg/>").unwrap();
    assert_eq!(IconAssets::detect(&dir), IconAssets { svg: true, ..Default::default() });
    std::fs::write(dir.join("icon.svg"), "<svg/>").unwrap();
    assert_eq!(IconAssets::detect(&dir), IconAssets::ALL);
    let _ = std::fs::remove_dir_all(&dir);

    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.shell_root_html = r#"<div id="ae-root">Content</div>"#.to_string();
    artifacts.route = "/".to_string();
    let head = WebHeadConfig { icon_assets: Some(IconAssets::default()), ..Default::default() };
    let (chunk1, _, _, _) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
        &artifacts,
        "",
        "h",
        "{}",
        None,
        true,
        None,
        None,
        None,
        None,
        None,
        false,
        None,
        None,
        None,
        Some(&head),
        false,
    );
    assert!(!chunk1.contains("icon"), "{chunk1}");
}

#[test]
fn test_og_image_only_when_named() {
    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.page_title = "T".to_string();
    artifacts.route = "/t".to_string();
    let head = WebHeadConfig::default();
    let tags = format_seo_meta_tags_with_config(&artifacts, None, &head);
    assert!(!tags.contains("og:image"), "{tags}");
    assert!(!tags.contains("twitter:card"), "{tags}");

    let head = WebHeadConfig { og_image: Some("/og.png".to_string()), ..Default::default() };
    let tags = format_seo_meta_tags_with_config(&artifacts, Some("https://x.dev"), &head);
    assert!(tags.contains(r#"<meta property="og:image" content="https://x.dev/og.png">"#));
    assert!(tags.contains("twitter:card"), "{tags}");

    artifacts.og_image = Some("/page.png".to_string());
    let tags = format_seo_meta_tags_with_config(&artifacts, None, &head);
    assert!(tags.contains(r#"<meta property="og:image" content="/page.png">"#), "{tags}");
}

/// The app's host functions load on full pages, after the runtime and
/// before the route script, and never in a fragment.
#[test]
fn host_functions_script_loads_after_the_runtime_on_full_pages() {
    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.shell_root_html = r#"<div id="ae-root">Content</div>"#.to_string();
    artifacts.route = "/".to_string();
    let head = WebHeadConfig {
        host_functions_script: Some("/_aether/scripts/host_functions.abc123.js".to_string()),
        ..Default::default()
    };
    let tag = r#"<script type="module" src="/_aether/scripts/host_functions.abc123.js"></script>"#;
    let chunks = |standalone: bool, head: &WebHeadConfig| {
        let (c1, c2, _, tail) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
            &artifacts,
            "",
            "h",
            "{}",
            None,
            standalone,
            None,
            None,
            None,
            None,
            None,
            false,
            None,
            None,
            None,
            Some(head),
            false,
        );
        format!("{c1}{c2}{tail}")
    };

    let page = chunks(true, &head);
    let at = page.find(tag).unwrap_or_else(|| panic!("no host functions tag:\n{page}"));
    let runtime_at = page.find("__AE_RUNTIME__").expect("runtime tag");
    let boot_at = page.find("__AE_BOOT__").expect("boot tag");
    assert!(runtime_at < at && at < boot_at, "{page}");

    assert!(!chunks(false, &head).contains("host_functions"));
    assert!(!chunks(true, &WebHeadConfig::default()).contains("host_functions"));
}

/// Package `web.host_functions` scripts load as deferred classic scripts on full
/// pages after the runtime and before the app's `host_functions_script`, respect
/// `base_path` and HTML escaping, deduplicate against already-loaded tags (including
/// a view template's `web.html`), and never emit on fragments.
#[test]
fn package_host_functions_scripts_emit_ordered_escaped_and_deduplicated() {
    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.is_trusted = true;
    artifacts.shell_root_html =
        r#"<div id="ae-root"><script src="/native_views/Already/web/view.js" defer></script></div>"#
            .to_string();
    artifacts.script_urls = Some(vec!["/native_views/Companion/web/hf.js".to_string()]);
    artifacts.route = "/".to_string();
    let head = WebHeadConfig {
        host_functions_script: Some("/_aether/scripts/host_functions.abc123.js".to_string()),
        package_host_functions_scripts: vec![
            "/native_views/ThreeLive/web/three_live_view.js".to_string(),
            "/native_views/ThreeLive/web/three_live_view.js".to_string(),
            "/native_views/Already/web/view.js".to_string(),
            "/native_views/Companion/web/hf.js".to_string(),
            "/native_views/Esc&\"/web/hf.js".to_string(),
            "https://evil.example/ignore.js".to_string(),
        ],
        ..Default::default()
    };
    let render = |standalone: bool, head: &WebHeadConfig| {
        let (c1, c2, _, tail) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
            &artifacts,
            "",
            "h",
            "{}",
            None,
            standalone,
            None,
            None,
            None,
            None,
            None,
            false,
            None,
            None,
            None,
            Some(head),
            false,
        );
        format!("{c1}{c2}{tail}")
    };

    let page = crate::url_base::with_url_base("/app", "", || render(true, &head));
    let pkg_tag = r#"<script src="/app/native_views/ThreeLive/web/three_live_view.js" defer></script>"#;
    let esc_tag = r#"<script src="/app/native_views/Esc&amp;&quot;/web/hf.js" defer></script>"#;
    let app_tag = r#"<script type="module" src="/app/_aether/scripts/host_functions.abc123.js"></script>"#;
    let rt_at = page.find("__AE_RUNTIME__").expect("runtime tag");
    let pkg_at = page.find(pkg_tag).unwrap_or_else(|| panic!("missing pkg tag:\n{page}"));
    let app_at = page.find(app_tag).expect("app host_functions tag");
    let boot_at = page.find("__AE_BOOT__").expect("boot tag");
    assert!(rt_at < pkg_at && pkg_at < app_at && app_at < boot_at, "{page}");
    assert_eq!(page.matches(pkg_tag).count(), 1, "dedup duplicate entries");
    assert!(page.contains(esc_tag), "HTML escaping + base_path:\n{page}");
    assert_eq!(
        page.matches("/native_views/Already/web/view.js").count(),
        1,
        "dedup against shell_root_html:\n{page}"
    );
    assert_eq!(
        page.matches("/native_views/Companion/web/hf.js").count(),
        1,
        "dedup against companion script_urls:\n{page}"
    );
    assert!(!page.contains("evil.example"), "reject non-native_views URL");

    let frag = crate::url_base::with_url_base("/app", "", || render(false, &head));
    assert!(!frag.contains(pkg_tag), "must not emit on fragments");
}

/// `web.head.qr_decoder` reaches the runtime as `sys.qr_decoder`, and only when configured.
#[test]
fn qr_decoder_is_published_in_the_system_tag_when_configured() {
    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.shell_root_html = r#"<div id="ae-root">Content</div>"#.to_string();
    artifacts.route = "/".to_string();
    let page = |head: &WebHeadConfig| {
        let (c1, c2, _, tail) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
            &artifacts,
            "",
            "h",
            "{}",
            None,
            true,
            None,
            None,
            None,
            None,
            None,
            false,
            None,
            None,
            None,
            Some(head),
            false,
        );
        format!("{c1}{c2}{tail}")
    };
    let head =
        WebHeadConfig { qr_decoder: Some("/vendor/jsQR.js".to_string()), ..Default::default() };
    assert!(page(&head).contains(r#""qr_decoder":"/vendor/jsQR.js""#), "{}", page(&head));
    // (The inlined runtime mentions the key; only the system tag carries it as JSON.)
    assert!(!page(&WebHeadConfig::default()).contains(r#""qr_decoder":"#));
    let parsed: WebHeadConfig =
        serde_json::from_str(r#"{"qr_decoder": "/vendor/jsQR.js"}"#).expect("web.head parses");
    assert_eq!(parsed.qr_decoder.as_deref(), Some("/vendor/jsQR.js"));
}

#[test]
fn test_build_aether_html_chunks_inline_strategies() {
    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.shell_root_html = r#"<div id="ae-root">Content</div>"#.to_string();
    artifacts.page_title = "Test Page".to_string();
    artifacts.route = "/test".to_string();

    // 1. inline: "never"
    let fw_never = crate::css::FrameworkStylesConfig {
        inline: crate::css::StyleInlineStrategy::Never,
        ..Default::default()
    };
    let (chunk_never, _, _, _) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
        &artifacts,
        "",
        "hash_never",
        "{}",
        None,
        true,
        None,
        None,
        None,
        None,
        None,
        false,
        None,
        None,
        Some(&fw_never),
        None,
        true,
    );
    assert!(!chunk_never.contains(r#"<style id="__AE_INLINE_STYLES__""#));
    assert!(!chunk_never.contains(r#"rel="preload" as="style""#));
    assert!(chunk_never.contains(
        r#"<link id="__AE_STYLES__" rel="stylesheet" href="/_aether/styles/aether.hash_never.css""#
    ));

    // 2. inline: "cold" with css_content provided (cold load)
    let fw_cold = crate::css::FrameworkStylesConfig {
        inline: crate::css::StyleInlineStrategy::Cold,
        ..Default::default()
    };
    let (chunk_cold, _, _, _) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
        &artifacts,
        ".ae-root { color: red; }",
        "hash_cold",
        "{}",
        None,
        true,
        None,
        None,
        None,
        None,
        None,
        false,
        None,
        None,
        Some(&fw_cold),
        None,
        true,
    );
    assert!(chunk_cold.contains(r#"<style id="__AE_INLINE_STYLES__""#));
    assert!(chunk_cold.contains(r#"<link id="__AE_STYLES__" rel="preload""#));
    assert!(chunk_cold.contains(r#"href="/_aether/styles/aether.hash_cold.css""#));
    assert!(chunk_cold.contains(r#"as="style""#));
    assert!(!chunk_cold.contains(r#"rel="stylesheet""#));

    // 3. inline: "cold" with empty css_content (warm load / cached client styles)
    let (chunk_warm, _, _, _) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
        &artifacts,
        "",
        "hash_cold",
        "{}",
        None,
        true,
        None,
        None,
        None,
        None,
        None,
        false,
        None,
        None,
        Some(&fw_cold),
        None,
        true,
    );
    assert!(!chunk_warm.contains(r#"<style id="__AE_INLINE_STYLES__""#));
    assert!(chunk_warm.contains(
        r#"<link id="__AE_STYLES__" rel="stylesheet" href="/_aether/styles/aether.hash_cold.css""#
    ));
}

/// The boot contract at the page-assembly level: every delivery shape, warm
/// or cold, emits the same phase layout in the body -- the runtime's
/// executing tag, then the program module, then `__AE_BOOT__` -- and
/// nothing else initiates hydration.
#[test]
fn test_engine_chunk_phase_order_is_identical_for_warm_and_cold() {
    use crate::css::{FrameworkScriptsConfig, ScriptInlineStrategy};

    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.shell_root_html = r#"<div id="ae-root">Content</div>"#.to_string();
    artifacts.page_title = "Boot Order".to_string();
    artifacts.route = "/boot".to_string();
    artifacts.route_scripts = crate::html::route_scripts::RouteScripts {
        page_js: "(function(){})();".to_string(),
        page_hash: "0123abcd".to_string(),
        sandbox_js: None,
        sandbox_hash: None,
    };
    artifacts.deferred_fragments = vec![SlotFragment {
        slot_id: "slot_1".to_string(),
        html_content: "<p>late</p>".to_string(),
        timing: Some(FragmentTiming::Deferred),
        repeater_key: None,
    }];

    let build = |client_version: Option<&str>, strategy: ScriptInlineStrategy, standalone: bool| {
        let scripts = FrameworkScriptsConfig { inline: strategy };
        build_aether_html_chunks_from_artifacts_full(
            &artifacts,
            "",
            "css_hash",
            "{}",
            client_version,
            standalone,
            None,
            None,
            None,
            Some("(function(){/* runtime */})();"),
            Some("rt_hash"),
            false,
            None,
            None,
            None,
            Some(&scripts),
            None,
            false,
        )
    };

    let runtime_id = format!(r#"id="{}""#, ID_RUNTIME);
    let module_id = format!(
        r#"{}="{}boot.0123abcd.js""#,
        crate::html::route_scripts::ATTR_ROUTE_SCRIPT,
        crate::html::route_scripts::ROUTE_SCRIPTS_URL_PREFIX
    );
    let boot_id = format!(r#"id="{}""#, ID_BOOT);
    let preload = r#"<link rel="modulepreload" href="/_aether/scripts/aether.rt_hash.js">"#;
    let external_src = r#"src="/_aether/scripts/aether.rt_hash.js""#;

    // (client temperature, strategy, expected inline?)
    let cases = [
        (None, ScriptInlineStrategy::Cold, true),
        (Some("warm"), ScriptInlineStrategy::Cold, false),
        (Some("rt_hash"), ScriptInlineStrategy::Cold, false),
        (None, ScriptInlineStrategy::Always, true),
        (Some("warm"), ScriptInlineStrategy::Always, true),
        (None, ScriptInlineStrategy::Never, false),
        (Some("warm"), ScriptInlineStrategy::Never, false),
    ];
    for (client_version, strategy, inlined) in cases {
        let label = format!("client_version={:?} strategy={:?}", client_version, strategy);
        let (head, engine, deferred, _tail) = build(client_version, strategy, true);

        // 1. One phase layout: runtime, then module, then boot.
        let rt = engine
            .find(&runtime_id)
            .unwrap_or_else(|| panic!("{label}: runtime tag missing from engine chunk"));
        let md = engine
            .find(&module_id)
            .unwrap_or_else(|| panic!("{label}: module tag missing from engine chunk"));
        let bt = engine
            .find(&boot_id)
            .unwrap_or_else(|| panic!("{label}: boot tag missing from engine chunk"));
        assert!(
            rt < md && md < bt,
            "{label}: expected RUNTIME < MODULE < BOOT, got {rt} {md} {bt}"
        );
        assert!(
            engine.contains(&format!(
                r#"<script type="module" id="{}">window.Aether.boot();</script>"#,
                ID_BOOT
            )),
            "{label}: boot tag must call Aether.boot() without optional chaining"
        );

        // 2. The executing runtime tag lives in the body only, exactly once.
        assert_eq!(
            engine.matches(&runtime_id).count(),
            1,
            "{label}: exactly one runtime tag in the body"
        );
        assert!(!head.contains(&runtime_id), "{label}: no executing runtime tag in the head");
        assert_eq!(engine.matches(&boot_id).count(), 1, "{label}: exactly one boot tag");

        // 3. Delivery shape: inline (+ a cache-warming preload when a later
        // visit can use the cached copy, i.e. not under `Always`), or
        // external src.
        if inlined {
            assert!(engine.contains("/* runtime */"), "{label}: runtime must be inlined");
            assert!(!engine.contains(external_src), "{label}: inlined runtime has no src");
            assert_eq!(
                head.contains(preload),
                strategy == ScriptInlineStrategy::Cold,
                "{label}: only cold delivery warms the cache with a modulepreload"
            );
        } else {
            assert!(
                engine.contains(external_src),
                "{label}: warm delivery references the hashed file"
            );
            assert!(
                !engine.contains("/* runtime */"),
                "{label}: warm delivery does not inline the runtime"
            );
            assert!(
                !head.contains(preload),
                "{label}: a warm client already has the file; no preload"
            );
        }

        // 4. Nothing else initiates hydration.
        for (chunk_name, chunk) in [("head", &head), ("engine", &engine)] {
            assert!(
                !chunk.contains("__ae_q"),
                "{label}: {chunk_name} must not carry the retired __ae_q queue"
            );
            assert!(
                !chunk.contains("Aether?.init"),
                "{label}: {chunk_name} must not carry the retired init trailer"
            );
            assert!(
                !chunk.contains("DOMContentLoaded"),
                "{label}: {chunk_name} must not schedule hydration"
            );
        }

        // 5. Streamed deferred fragments come after the boot tag in the document; module scripts
        //    still execute only once parsing is complete, so `boot()` sees them all.
        assert_eq!(deferred.len(), 1, "{label}: deferred chunk emitted");
        assert!(
            !deferred[0].contains(&boot_id),
            "{label}: boot tag is not repeated in deferred chunks"
        );
    }

    // Embedded output defines no platform and initiates nothing: the host
    // that embeds it owns the runtime and calls `Aether.boot()` itself.
    let (head, engine, _deferred, _tail) = build(None, ScriptInlineStrategy::Cold, false);
    assert!(
        !head.contains(&runtime_id) && !engine.contains(&runtime_id),
        "embedded: no runtime tag"
    );
    assert!(!engine.contains(&boot_id), "embedded: no boot tag");
    assert!(engine.contains(&module_id), "embedded: program module still emitted");
}

#[test]
fn plugin_imports_come_only_from_configuration() {
    // A page with a native view, and react_bridge enabled with no imports:
    // the import map names only the plugin chunk. No library is implied.
    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.shell_root_html = r#"<div id="btn1" class="ae-native-view" data-native-view="NativeMapView" ae-component="NativeMapView" ae-props="{}"></div>"#.to_string();
    let bare = PluginDetails {
        load: "lazy".to_string(),
        preload: "auto".to_string(),
        imports: std::collections::BTreeMap::new(),
        hash: None,
    };
    let mut plugins = std::collections::BTreeMap::new();
    plugins.insert("react_bridge".to_string(), bare.clone());
    let tags = format_plugins_head_tags(&artifacts, &plugins);
    assert!(
        tags.contains(
            r#""aether/plugins/react_bridge":"/_aether/scripts/plugins/react_bridge.js""#
        ),
        "{tags}"
    );
    assert!(!tags.contains("\"react\""), "no implied import: {tags}");
    assert!(!tags.contains("https://"), "no implied CDN: {tags}");

    // Configured imports are mapped (and preloaded with the plugin).
    let mut configured = bare;
    configured.imports.insert("react".to_string(), "/vendor/react.js".to_string());
    plugins.insert("react_bridge".to_string(), configured);
    let tags = format_plugins_head_tags(&artifacts, &plugins);
    assert!(tags.contains(r#""react":"/vendor/react.js""#), "{tags}");
    assert!(tags.contains(r#"<link rel="modulepreload" href="/vendor/react.js">"#), "{tags}");

    // No plugins configured: nothing emitted.
    assert!(format_plugins_head_tags(&artifacts, &std::collections::BTreeMap::new()).is_empty());
}

#[test]
fn test_unified_plugins_head_tags_and_persistence() {
    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.required_plugins.insert("overlays".to_string());
    artifacts.required_components.push("CheckoutCard".to_string());
    artifacts.required_assets.push("/img/hero.webp".to_string());

    let mut plugins = std::collections::BTreeMap::new();
    let mut ov_details = PluginDetails {
        load: "lazy".to_string(),
        preload: "auto".to_string(),
        imports: std::collections::BTreeMap::new(),
        hash: None,
    };
    ov_details.imports.insert("popper".to_string(), "https://esm.sh/@popperjs/core@2".to_string());
    plugins.insert("overlays".to_string(), ov_details);

    let mut rb_details = PluginDetails {
        load: "lazy".to_string(),
        preload: "auto".to_string(),
        imports: std::collections::BTreeMap::new(),
        hash: Some("b4f81c9a".to_string()),
    };
    rb_details.imports.insert("react".to_string(), "https://esm.sh/react@19".to_string());
    plugins.insert("react_bridge".to_string(), rb_details);

    // 1. Tags emission: route has overlays, but not react_bridge
    let tags = format_plugins_head_tags(&artifacts, &plugins);
    assert!(tags.contains(r#"<script type="importmap">"#));
    assert!(tags.contains(r#""popper":"https://esm.sh/@popperjs/core@2""#));
    assert!(tags.contains(r#""aether/plugins/overlays":"/_aether/scripts/plugins/overlays.js""#));
    // overlays is preloaded because route has overlays
    assert!(
        tags.contains(r#"<link rel="modulepreload" href="/_aether/scripts/plugins/overlays.js">"#)
    );
    assert!(tags.contains(r#"<link rel="modulepreload" href="https://esm.sh/@popperjs/core@2">"#));
    // react_bridge has hash and is in import map, but not preloaded on this route
    assert!(tags.contains(
        r#""aether/plugins/react_bridge":"/_aether/scripts/plugins/react_bridge.b4f81c9a.js""#
    ));
    assert!(!tags.contains(
        r#"<link rel="modulepreload" href="/_aether/scripts/plugins/react_bridge.b4f81c9a.js">"#
    ));

    // 2. Test Protobuf round-trip persistence
    let proto = artifacts.to_proto_web_template();
    let restored = CanonicalLayoutArtifacts::from_proto_web_template(&proto, Some("/test"));
    assert!(restored.has_feature("overlays"));
    assert_eq!(restored.required_components, vec!["CheckoutCard"]);
    assert_eq!(restored.required_assets, vec!["/img/hero.webp"]);
}

#[test]
fn test_media_query_script_is_emitted_only_for_pages_that_need_it() {
    // The whole point of keeping this script out of the runtime bundle is
    // that a page paying for it must have asked for it. So the gate is the
    // behaviour under test, not an implementation detail.
    let plain = CanonicalLayoutArtifacts::default();
    assert_eq!(
        format_media_query_script(&plain),
        "",
        "a page with no media query and no viewport read should ship nothing"
    );

    // Queries alone: the matchMedia half is configured, the resize half is
    // not, because they are separate costs.
    let mut with_query = CanonicalLayoutArtifacts::default();
    with_query
        .media_queries
        .push(("sys.media.deadbeef".to_string(), "(min-width: 768px)".to_string()));
    let script = format_media_query_script(&with_query);
    assert!(script.contains(r#"window.__AE_MQ__={"sys.media.deadbeef":"(min-width: 768px)"}"#));
    // Asserted against the *assignment*, not the bare name: the script body
    // reads both globals unconditionally, so a substring test for the name
    // alone matches the script rather than the prelude that configures it.
    assert!(
        !script.contains("window.__AE_MQ_VP__="),
        "a media query needs no viewport numbers: {}",
        script
    );

    // Viewport alone: `useWindowDimensions` on a page with no query at all.
    let mut with_viewport = CanonicalLayoutArtifacts::default();
    with_viewport.needs_viewport = true;
    let script = format_media_query_script(&with_viewport);
    assert!(script.contains("window.__AE_MQ_VP__=true"));
    assert!(!script.contains("window.__AE_MQ__="), "no queries means no query map: {}", script);
}

#[test]
fn test_media_queries_survive_the_bundle_round_trip() {
    // A page served from a bundle takes a different path to the same HTML.
    // If the queries did not survive it, that page would render every
    // query unmatched and never correct itself, because the head script
    // that listens is gated on exactly this data being present.
    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts
        .media_queries
        .push(("sys.media.00c0ffee".to_string(), "(min-width: 640px)".to_string()));
    artifacts.media_queries.push(("sys.media.0badf00d".to_string(), "(hover: none)".to_string()));
    artifacts.needs_viewport = true;

    let proto = artifacts.to_proto_web_template();
    let restored = CanonicalLayoutArtifacts::from_proto_web_template(&proto, Some("/test"));

    assert_eq!(
        restored.media_queries, artifacts.media_queries,
        "keys must stay paired with their text"
    );
    assert!(restored.needs_viewport);
    assert!(!format_media_query_script(&restored).is_empty());
}

#[test]
fn test_state_slots_single_pass_splicing() {
    let mut screen = layout_rust_proto::UIScreen::new();
    let mut val_msg = layout_rust_proto::LiteralValue::new();
    val_msg.set_string_value("Alice");
    screen.initial_state_mut().insert("userName", val_msg.as_view());

    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);

    let mut txt = layout_rust_proto::UINode::new();
    txt.set_id("greeting");
    txt.set_type(layout_rust_proto::NodeType::Text);
    let mut bind = layout_rust_proto::StateBinding::new();
    bind.set_key("text");
    bind.ast_mut().ident_expr_mut().set_name("userName");
    txt.state_bindings_mut().push(bind);
    root.children_mut().push(txt);

    let mut inp = layout_rust_proto::UINode::new();
    inp.set_id("name_input");
    inp.set_type(layout_rust_proto::NodeType::Input);
    inp.set_input_state_key("userName");
    root.children_mut().push(inp);

    let mut sw = layout_rust_proto::UINode::new();
    sw.set_id("dark_switch");
    sw.set_type(layout_rust_proto::NodeType::Switch);
    let mut sw_bind = layout_rust_proto::StateBinding::new();
    sw_bind.set_key("checked");
    sw_bind.ast_mut().ident_expr_mut().set_name("isDark");
    sw.state_bindings_mut().push(sw_bind);
    root.children_mut().push(sw);

    screen.set_root(root);

    let reg = crate::css::FrozenAtomicRegistry::new(crate::css::CompilationMode::Development);
    let artifacts = crate::html::entry::transcode_upb_screen_direct(
        &screen,
        "/profile",
        "/_aether/styles/aether.css",
        "deadbeef",
        "{}",
        false,
        &reg,
    )
    .expect("transcode succeeds");

    assert_eq!(artifacts.state_slots.len(), 3);
    // Unchanged state returns Cow::Borrowed (zero copy, zero allocation)
    let unchanged =
        artifacts.render_shell_root_with_state(&serde_json::json!({"userName": "Alice"}));
    assert!(matches!(unchanged, std::borrow::Cow::Borrowed(_)));

    // Changed state splices all slots in a single pass
    let updated = artifacts.render_shell_root_with_state(&serde_json::json!({
        "userName": "Bob & <Carol>",
        "isDark": true
    }));
    assert!(matches!(updated, std::borrow::Cow::Owned(_)));
    assert!(updated
        .contains("<!--ae-s:greeting:userName-->Bob &amp; &lt;Carol&gt;<!--/ae-s:greeting-->"));
    assert!(updated.contains("value=\"Bob &amp; &lt;Carol&gt;\""));
    assert!(updated.contains("aria-checked=\"true\""));

    // Round-trip through ProtoWebLayoutTemplate / ProtoWebLayoutTemplateView preserves
    // state_slots
    let proto = artifacts.to_proto_web_template();
    let restored =
        CanonicalLayoutArtifacts::from_proto_web_template_view(proto.as_view(), Some("/profile"));
    assert_eq!(restored.state_slots, artifacts.state_slots);
    let restored_updated = restored.render_shell_root_with_state(&serde_json::json!({
        "userName": "Bob & <Carol>",
        "isDark": true
    }));
    assert_eq!(restored_updated.as_ref(), updated.as_ref());
}

#[test]
fn test_repeater_slots_phase2_splicing_and_windowing() {
    let mut screen = layout_rust_proto::UIScreen::new();
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);

    let mut tbody = layout_rust_proto::UINode::new();
    tbody.set_id("tbody");
    tbody.set_type(layout_rust_proto::NodeType::Stack);
    tbody.set_semantic_tag(layout_rust_proto::SemanticTag::Tbody);

    let mut each = layout_rust_proto::UINode::new();
    each.set_id("rows_each");
    each.set_type(layout_rust_proto::NodeType::Each);
    let mut rep = layout_rust_proto::RepeaterInfo::new();
    rep.set_items_state_key("state.rows");
    rep.set_item_variable_name("row");
    rep.set_index_variable_name("idx");
    each.set_repeater(rep);

    let mut tr = layout_rust_proto::UINode::new();
    tr.set_type(layout_rust_proto::NodeType::Box);
    tr.set_semantic_tag(layout_rust_proto::SemanticTag::Tr);

    let mut td = layout_rust_proto::UINode::new();
    td.set_type(layout_rust_proto::NodeType::Text);
    td.set_semantic_tag(layout_rust_proto::SemanticTag::Td);
    let mut b_label = layout_rust_proto::StateBinding::new();
    b_label.set_key("text");
    b_label.ast_mut().ident_expr_mut().set_name("row.label");
    td.state_bindings_mut().push(b_label);
    tr.children_mut().push(td);
    each.children_mut().push(tr);
    tbody.children_mut().push(each);
    root.children_mut().push(tbody);
    screen.set_root(root);

    let reg = crate::css::FrozenAtomicRegistry::new(crate::css::CompilationMode::Production);
    let empty_state = serde_json::json!({"rows": []});
    let compile_art = crate::html::entry::transcode_upb_screen_direct_with_parsed_state(
        &screen,
        "/bench",
        "/_aether/styles/aether.css",
        "deadbeef",
        Some(&empty_state),
        false,
        &reg,
        false,
        &crate::lazy_scroll::SsrRenderOptions::default(),
    )
    .expect("compile transcode succeeds");
    assert_eq!(compile_art.repeater_slots.len(), 1);

    let proto = compile_art.to_proto_web_template();
    let restored =
        CanonicalLayoutArtifacts::from_proto_web_template_view(proto.as_view(), Some("/bench"));
    assert_eq!(restored.repeater_slots, compile_art.repeater_slots);

    for count in [5usize, 50usize] {
        let rows: Vec<serde_json::Value> = (0..count)
            .map(|i| serde_json::json!({"id": i + 1, "label": format!("Row <{}>", i + 1)}))
            .collect();
        let req_state = serde_json::json!({"rows": rows});
        let direct_art = crate::html::entry::transcode_upb_screen_direct_with_parsed_state(
            &screen,
            "/bench",
            "/_aether/styles/aether.css",
            "deadbeef",
            Some(&req_state),
            false,
            &reg,
            false,
            &crate::lazy_scroll::SsrRenderOptions::default(),
        )
        .expect("direct transcode succeeds");
        let spliced_html = restored.render_shell_root_with_state(&req_state);
        assert_eq!(
            spliced_html.as_ref(),
            direct_art.shell_root_html,
            "Phase 2 RepeaterSlot splice must match direct UPB transcoding for count={count}"
        );
    }
}

#[test]
fn test_ssr_document_lang_dir_and_ae_system_bootstrap() {
    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.shell_root_html = r#"<div id="ae-root">c</div>"#.to_string();
    artifacts.page_title = "RTL Screen".to_string();
    artifacts.route = "/rtl".to_string();

    let state_rtl = r#"{"sys":{"locale":"ar-EG","dir":"rtl"}}"#;
    let (c1, c2, _, c4) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
        &artifacts, "", "h", state_rtl, None, true, None, None, None, None, None, false, None,
        None, None, None, false,
    );
    let page = format!("{c1}{c2}{c4}");
    assert!(page.contains(r#"<html lang="ar-EG" dir="rtl""#), "{page}");
    assert!(page.contains(r#""locale":"ar-EG","dir":"rtl""#), "{page}");
    assert!(!page.contains(r#""lang":"#), "{page}");

    // Screen-pinned language tag overrides <html lang> while keeping app locale in
    // __AE_SYSTEM__.locale
    let mut pinned = artifacts.clone();
    pinned.language_tag = Some("ja-JP".to_string());
    pinned.layout_direction = Some("ltr".to_string());
    let state_en = r#"{"sys":{"locale":"en-US","dir":"ltr"}}"#;
    let (pc1, pc2, _, pc4) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
        &pinned, "", "h", state_en, None, true, None, None, None, None, None, false, None, None,
        None, None, false,
    );
    let pinned_page = format!("{pc1}{pc2}{pc4}");
    assert!(pinned_page.contains(r#"<html lang="ja-JP" dir="ltr""#), "{pinned_page}");
    assert!(
        pinned_page.contains(r#""locale":"en-US","dir":"ltr","lang":"ja-JP""#),
        "{pinned_page}"
    );
}

#[test]
fn test_seo_hreflang_links_only_when_multilingual() {
    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.page_title = "Title".to_string();
    artifacts.description = Some("Desc".to_string());
    artifacts.route = "/docs".to_string();

    let mut head_single = WebHeadConfig::default();
    head_single.supported_locales = vec!["en".to_string()];
    let seo_single =
        format_seo_meta_tags_with_config(&artifacts, Some("https://aether.dev"), &head_single);
    assert!(!seo_single.contains("hreflang="), "{seo_single}");

    let mut head_multi = head_single.clone();
    head_multi.supported_locales = vec!["en".to_string(), "ar-EG".to_string()];
    let seo_multi =
        format_seo_meta_tags_with_config(&artifacts, Some("https://aether.dev"), &head_multi);
    assert!(
        seo_multi.contains(
            r#"<link rel="alternate" hreflang="en" href="https://aether.dev/docs?lang=en">"#
        ),
        "{seo_multi}"
    );
    assert!(
        seo_multi.contains(
            r#"<link rel="alternate" hreflang="ar-EG" href="https://aether.dev/docs?lang=ar-EG">"#
        ),
        "{seo_multi}"
    );
    assert!(
        seo_multi.contains(
            r#"<link rel="alternate" hreflang="x-default" href="https://aether.dev/docs">"#
        ),
        "{seo_multi}"
    );
}

#[test]
fn test_seo_hreflang_and_canonical_use_locale_prefixes() {
    let artifacts = CanonicalLayoutArtifacts { route: "/docs".to_string(), ..Default::default() };
    let mut head = WebHeadConfig::default();
    head.supported_locales = vec!["en".to_string(), "es".to_string(), "en-XA".to_string()];
    head.default_locale = "en".to_string();
    head.locale_url_prefix = true;
    let seo = format_seo_meta_tags_for_locale(&artifacts, Some("https://aether.dev/"), &head, "es");
    assert!(seo.contains(r#"<link rel="canonical" href="https://aether.dev/es/docs">"#), "{seo}");
    assert!(seo.contains(r#"hreflang="en" href="https://aether.dev/docs""#), "{seo}");
    assert!(seo.contains(r#"hreflang="es" href="https://aether.dev/es/docs""#), "{seo}");
    assert!(seo.contains(r#"hreflang="x-default" href="https://aether.dev/docs""#), "{seo}");
    assert!(!seo.contains("?lang="), "no query alternates with prefixes: {seo}");
    assert!(!seo.contains("en-XA"), "{seo}");

    let default_page =
        format_seo_meta_tags_for_locale(&artifacts, Some("https://aether.dev"), &head, "en");
    assert!(
        default_page.contains(r#"<link rel="canonical" href="https://aether.dev/docs">"#),
        "{default_page}"
    );

    head.prefix_default_locale = true;
    let prefixed_default =
        format_seo_meta_tags_for_locale(&artifacts, Some("https://aether.dev"), &head, "en");
    assert!(
        prefixed_default.contains(r#"<link rel="canonical" href="https://aether.dev/en/docs">"#),
        "{prefixed_default}"
    );
    assert!(
        prefixed_default.contains(r#"hreflang="x-default" href="https://aether.dev/en/docs""#),
        "{prefixed_default}"
    );
}

#[test]
fn test_seo_urls_follow_the_static_build_base_path_and_url_style() {
    let artifacts = CanonicalLayoutArtifacts {
        route: "/docs/why".to_string(),
        og_image: Some("/images/og.png".to_string()),
        ..Default::default()
    };
    let mut head = WebHeadConfig::default();
    head.supported_locales = vec!["en".to_string(), "es".to_string()];
    head.default_locale = "en".to_string();
    head.locale_url_prefix = true;
    let seo = crate::url_base::with_url_base("/apps/site", "html", || {
        format_seo_meta_tags_for_locale(&artifacts, Some("https://aether.dev"), &head, "es")
    });
    assert!(
        seo.contains(
            r#"<link rel="canonical" href="https://aether.dev/apps/site/es/docs/why.html">"#
        ),
        "{seo}"
    );
    assert!(
        seo.contains(
            r#"<meta property="og:url" content="https://aether.dev/apps/site/es/docs/why.html">"#
        ),
        "{seo}"
    );
    assert!(
        seo.contains(r#"hreflang="en" href="https://aether.dev/apps/site/docs/why.html""#),
        "{seo}"
    );
    assert!(
        seo.contains(r#"hreflang="x-default" href="https://aether.dev/apps/site/docs/why.html""#),
        "{seo}"
    );
    assert!(
        seo.contains(
            r#"<meta property="og:image" content="https://aether.dev/apps/site/images/og.png">"#
        ),
        "{seo}"
    );

    // A clean-URL server base keeps routes extensionless.
    let clean = crate::url_base::with_url_base("/site", "clean", || {
        format_seo_meta_tags_for_locale(&artifacts, Some("https://aether.dev"), &head, "en")
    });
    assert!(
        clean.contains(r#"<link rel="canonical" href="https://aether.dev/site/docs/why">"#),
        "{clean}"
    );

    // Outside a static build's scope (the server), URLs stay canonical.
    let server =
        format_seo_meta_tags_for_locale(&artifacts, Some("https://aether.dev"), &head, "en");
    assert!(
        server.contains(r#"<link rel="canonical" href="https://aether.dev/docs/why">"#),
        "{server}"
    );
}

#[test]
fn test_seo_hreflang_omits_pseudo_locales() {
    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.page_title = "Title".to_string();
    artifacts.route = "/docs".to_string();

    // Only one real locale plus pseudo-locales: not multilingual for crawlers.
    let mut head = WebHeadConfig::default();
    head.supported_locales = vec!["en".to_string(), "en-XA".to_string(), "ar-XB".to_string()];
    let seo = format_seo_meta_tags_with_config(&artifacts, Some("https://aether.dev"), &head);
    assert!(!seo.contains("hreflang="), "{seo}");

    head.supported_locales =
        vec!["en".to_string(), "ja".to_string(), "en-XA".to_string(), "ar-XB".to_string()];
    let seo = format_seo_meta_tags_with_config(&artifacts, Some("https://aether.dev"), &head);
    assert!(seo.contains(r#"hreflang="en""#), "{seo}");
    assert!(seo.contains(r#"hreflang="ja""#), "{seo}");
    assert!(seo.contains(r#"hreflang="x-default""#), "{seo}");
    assert!(!seo.contains("XA") && !seo.contains("XB"), "{seo}");
}

#[test]
fn test_seo_hreflang_lists_only_the_page_translations() {
    let artifacts =
        CanonicalLayoutArtifacts { route: "/docs/i18n".to_string(), ..Default::default() };
    let mut head = WebHeadConfig::default();
    head.supported_locales = ["en", "es", "ar", "ja"].iter().map(|s| s.to_string()).collect();
    head.default_locale = "en".to_string();
    head.locale_url_prefix = true;
    head.page_locales = Some(vec!["en".to_string(), "ES".to_string()]);
    let site = Some("https://aether.dev");

    // A translated page: alternates are the translations only.
    let es = format_seo_meta_tags_for_locale(&artifacts, site, &head, "es");
    assert!(
        es.contains(r#"<link rel="canonical" href="https://aether.dev/es/docs/i18n">"#),
        "{es}"
    );
    assert!(es.contains(r#"hreflang="en" href="https://aether.dev/docs/i18n""#), "{es}");
    assert!(es.contains(r#"hreflang="es" href="https://aether.dev/es/docs/i18n""#), "{es}");
    assert!(es.contains(r#"hreflang="x-default" href="https://aether.dev/docs/i18n""#), "{es}");
    assert!(!es.contains(r#"hreflang="ja""#) && !es.contains(r#"hreflang="ar""#), "{es}");

    // An untranslated fallback: canonical to the original, no alternates.
    let ja = format_seo_meta_tags_for_locale(&artifacts, site, &head, "ja");
    assert!(ja.contains(r#"<link rel="canonical" href="https://aether.dev/docs/i18n">"#), "{ja}");
    assert!(
        ja.contains(r#"<meta property="og:url" content="https://aether.dev/docs/i18n">"#),
        "{ja}"
    );
    assert!(!ja.contains("hreflang="), "{ja}");

    // Only the default locale exists: nothing to advertise.
    head.page_locales = Some(vec!["en".to_string()]);
    head.markdown_alternate = true;
    let en = format_seo_meta_tags_for_locale(&artifacts, site, &head, "en");
    assert!(en.contains(r#"<link rel="canonical" href="https://aether.dev/docs/i18n">"#), "{en}");
    assert!(
        en.contains(
            r#"<link rel="alternate" type="text/markdown" href="https://aether.dev/docs/i18n?format=md">"#
        ),
        "{en}"
    );
    assert!(!en.contains("hreflang="), "{en}");
    head.markdown_alternate = false;

    // Query strategy: same filtering, `?lang=` alternates.
    head.locale_url_prefix = false;
    head.page_locales = Some(vec!["en".to_string(), "es".to_string()]);
    let q = format_seo_meta_tags_for_locale(&artifacts, site, &head, "ja");
    assert!(q.contains(r#"<link rel="canonical" href="https://aether.dev/docs/i18n">"#), "{q}");
    assert!(!q.contains("hreflang="), "{q}");
    let q_es = format_seo_meta_tags_for_locale(&artifacts, site, &head, "es");
    assert!(
        q_es.contains(r#"hreflang="es" href="https://aether.dev/docs/i18n?lang=es""#),
        "{q_es}"
    );
    assert!(!q_es.contains(r#"hreflang="ja""#), "{q_es}");
}

#[test]
fn test_detect_os_from_headers_and_ssr_stamping() {
    assert_eq!(detect_os_from_headers(Some("\"macOS\""), None), Some("macos"));
    assert_eq!(detect_os_from_headers(Some("\"iOS\""), None), Some("ios"));
    assert_eq!(detect_os_from_headers(Some("\"Android\""), None), Some("android"));
    assert_eq!(detect_os_from_headers(Some("\"Windows\""), None), Some("windows"));
    assert_eq!(detect_os_from_headers(Some("\"Chrome OS\""), None), Some("chromeos"));
    assert_eq!(detect_os_from_headers(Some("\"Linux\""), None), Some("linux"));
    assert_eq!(
        detect_os_from_headers(
            None,
            Some("Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X)")
        ),
        Some("ios")
    );
    assert_eq!(
        detect_os_from_headers(None, Some("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)")),
        Some("macos")
    );
    assert_eq!(
        detect_os_from_headers(None, Some("Mozilla/5.0 (X11; CrOS x86_64 14541.0.0)")),
        Some("chromeos")
    );

    let mut artifacts = CanonicalLayoutArtifacts::default();
    artifacts.shell_root_html = r#"<div id="ae-root">c</div>"#.to_string();
    artifacts.page_title = "T".to_string();
    artifacts.route = "/t".to_string();

    let (c1, c2, _, _) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
        &artifacts,
        "",
        "h",
        r#"{"sys":{"os":"macos"}}"#,
        None,
        true,
        None,
        None,
        None,
        None,
        None,
        false,
        None,
        None,
        None,
        None,
        false,
    );
    assert!(c1.contains(r#"data-os="macos""#), "c1 must stamp data-os: {c1}");
    assert!(
        c2.contains(r#""platform":"web","os":"macos""#),
        "c2 must include os in __AE_SYSTEM__: {c2}"
    );
    assert!(
        c2.contains(r#"<script id="__AE_STATE__" type="application/json">{}</script>"#),
        "sys.os must be stripped from __AE_STATE__: {c2}"
    );
}

#[test]
fn test_default_clean_state_borrows_shell_root_and_strips_i18n_internal_keys() {
    let mut screen = layout_rust_proto::UIScreen::new();
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);

    let mut each = layout_rust_proto::UINode::new();
    each.set_id("items_each");
    each.set_type(layout_rust_proto::NodeType::Each);
    let mut rep = layout_rust_proto::RepeaterInfo::new();
    rep.set_items_state_key("state.items");
    rep.set_item_variable_name("item");
    rep.set_index_variable_name("idx");
    each.set_repeater(rep);

    let mut li = layout_rust_proto::UINode::new();
    li.set_type(layout_rust_proto::NodeType::Text);
    li.set_semantic_tag(layout_rust_proto::SemanticTag::Li);
    let mut b_text = layout_rust_proto::StateBinding::new();
    b_text.set_key("text");
    {
        let mut cond_arg = expr_rust_proto::Expr::new();
        cond_arg.call_expr_mut().set_function("!_");
        let mut not_operand = expr_rust_proto::Expr::new();
        not_operand.ident_expr_mut().set_name("item.done");
        cond_arg.call_expr_mut().args_mut().push(not_operand);

        let mut true_arg = expr_rust_proto::Expr::new();
        true_arg.ident_expr_mut().set_name("item.label");

        let mut false_arg = expr_rust_proto::Expr::new();
        false_arg.const_expr_mut().set_string_value("Done");

        b_text.ast_mut().call_expr_mut().set_function("_?_:_");
        b_text.ast_mut().call_expr_mut().args_mut().push(cond_arg);
        b_text.ast_mut().call_expr_mut().args_mut().push(true_arg);
        b_text.ast_mut().call_expr_mut().args_mut().push(false_arg);
    }
    li.state_bindings_mut().push(b_text);
    each.children_mut().push(li);
    root.children_mut().push(each);
    screen.set_root(root);

    let reg = crate::css::FrozenAtomicRegistry::new(crate::css::CompilationMode::Production);
    let default_state = serde_json::json!({
        "items": [{"label": "Item", "done": false}],
        "__i18n_messages": {"en": {"hello": "Hello"}},
        "__i18n_screen_locale": "en",
    });
    let mut artifacts = crate::html::entry::transcode_upb_screen_direct_with_parsed_state(
        &screen,
        "/todo",
        "/_aether/styles/aether.css",
        "deadbeef",
        Some(&default_state),
        false,
        &reg,
        false,
        &crate::lazy_scroll::SsrRenderOptions::default(),
    )
    .expect("compile transcode succeeds");
    artifacts.dynamic_state = default_state.clone();
    assert_eq!(artifacts.repeater_slots.len(), 1);

    let req_state = serde_json::json!({
        "items": [{"label": "Item", "done": false}],
        "__i18n_messages": {"en": {"hello": "Hello"}},
        "__i18n_screen_locale": "en",
        "sys": {"theme": "dark", "locale": "en-US", "dir": "ltr"},
    });

    let rendered = artifacts.render_shell_root_with_default_clean_state(&req_state);
    assert!(
        matches!(rendered, std::borrow::Cow::Borrowed(_)),
        "Expected Cow::Borrowed fast path when non-sys state matches default"
    );
    let outer_cache: Vec<Vec<Option<crate::expr::EvalScalar<'_>>>> = artifacts.repeater_slots[0]
        .templates
        .iter()
        .map(|t| {
            let mut v = Vec::new();
            t.plan.precompute_outer(Some(&req_state), &mut v);
            v
        })
        .collect();
    assert!(
        artifacts.repeater_slots[0].is_unchanged_from_default(
            &req_state,
            &artifacts.dynamic_state,
            &outer_cache,
        ),
        "RepeaterSlot with Cond/Not(Path) and injected sys/i18n keys must report unchanged"
    );

    let (_, c2, _, _) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
        &artifacts,
        "",
        "h",
        &req_state.to_string(),
        None,
        true,
        None,
        None,
        None,
        None,
        None,
        false,
        None,
        None,
        None,
        None,
        false,
    );
    assert!(
        !c2.contains("__i18n_messages") && !c2.contains("__i18n_screen_locale"),
        "Internal i18n dictionary keys must be stripped from __AE_STATE__: {c2}"
    );

    let (_, pc2, _, _) = build_aether_html_chunks_from_artifacts_with_parsed_state(
        &artifacts,
        "",
        "h",
        Some(&req_state),
        None,
        true,
        None,
        None,
        None,
        None,
        None,
        false,
        None,
        None,
        None,
        None,
        None,
        false,
        false,
    );
    assert!(
        !pc2.contains("__i18n_messages") && !pc2.contains("__i18n_screen_locale"),
        "Internal i18n dictionary keys must be stripped from parsed __AE_STATE__: {pc2}"
    );
}

#[test]
fn test_notifications_policy_tag_and_trigger_rendering() {
    let reg = crate::css::FrozenAtomicRegistry::new(crate::css::CompilationMode::Production);
    let mut screen = layout_rust_proto::UIScreen::new();
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);

    let mut on_notif = layout_rust_proto::Action::new();
    on_notif.set_trigger(TRIGGER_NOTIFICATION);
    let mut set_cmd = layout_rust_proto::Command::new();
    set_cmd.set_type(layout_rust_proto::CommandType::SetState);
    let mut sp = layout_rust_proto::SetStateParams::new();
    sp.set_key("session.lastNotifId");
    sp.value_expr_mut().ident_expr_mut().set_name("$event.id");
    set_cmd.set_set_state_params(sp);
    on_notif.commands_mut().push(set_cmd);
    root.actions_mut().push(on_notif);
    screen.set_root(root);

    let artifacts = crate::html::entry::transcode_upb_screen_direct_with_parsed_state(
        &screen,
        "/watch",
        "/_aether/styles/aether.css",
        "deadbeef",
        None,
        false,
        &reg,
        false,
        &crate::lazy_scroll::SsrRenderOptions::default(),
    )
    .expect("compile transcode succeeds");
    assert!(
        artifacts.has_feature("notifications"),
        "onNotification trigger must mark notifications feature as required"
    );
    assert!(
        artifacts.shell_root_html.contains(&format!("{ATTR_ON_NOTIFICATION}=\"")),
        "Root element must render {ATTR_ON_NOTIFICATION} attribute, got: {}",
        artifacts.shell_root_html
    );

    let mut plugins = std::collections::BTreeMap::new();
    plugins.insert(
        "notifications".to_string(),
        PluginDetails {
            load: "lazy".to_string(),
            hash: Some("deadbeef".to_string()),
            ..Default::default()
        },
    );
    let head_cfg = WebHeadConfig {
        plugins: plugins.clone(),
        notifications_policy_json: Some(
            r#"{"register_endpoint":"/_aether/api/v1/push/register","unregister_endpoint":"/_aether/api/v1/push/unregister","foreground":"action","vapid_public_key":"BKey</script>","routes":["/","/watch"]}"#.to_string(),
        ),
        ..Default::default()
    };

    let (chunk1, chunk2, _, _) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
        &artifacts,
        "",
        "h",
        "{}",
        None,
        true,
        None,
        None,
        None,
        None,
        None,
        false,
        None,
        None,
        None,
        Some(&head_cfg),
        false,
    );
    assert!(
        chunk1.contains("/_aether/scripts/plugins/notifications.deadbeef.js"),
        "Standalone page with notifications policy must modulepreload notifications plugin: {chunk1}"
    );
    assert!(
        chunk2.contains(&format!("<script id=\"{ID_NOTIFICATIONS}\" type=\"application/json\">")),
        "Standalone page must emit {ID_NOTIFICATIONS} JSON bootstrap script: {chunk2}"
    );
    assert!(
        chunk2.contains("BKey\\u003c/script>"),
        "JSON bootstrap script must escape '<' to prevent script tag breakout: {chunk2}"
    );

    // Embedded fragment (`is_standalone_page == false`) must NOT emit `__AE_NOTIFICATIONS__`.
    let (_, frag_chunk2, _, _) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
        &artifacts,
        "",
        "h",
        "{}",
        None,
        false,
        None,
        None,
        None,
        None,
        None,
        false,
        None,
        None,
        None,
        Some(&head_cfg),
        false,
    );
    assert!(
        !frag_chunk2.contains(ID_NOTIFICATIONS),
        "Embedded fragment must never emit {ID_NOTIFICATIONS}: {frag_chunk2}"
    );

    // Even on a route without `onNotification`, having `notifications_policy_json` configured
    // must preload the lazy `notifications` plugin so cold-start/background push message
    // listeners and account-change hooks attach on page boot.
    let mut plain_screen = layout_rust_proto::UIScreen::new();
    let mut plain_root = layout_rust_proto::UINode::new();
    plain_root.set_id("root");
    plain_root.set_type(layout_rust_proto::NodeType::Stack);
    plain_screen.set_root(plain_root);
    let plain_artifacts = crate::html::entry::transcode_upb_screen_direct_with_parsed_state(
        &plain_screen,
        "/home",
        "/_aether/styles/aether.css",
        "deadbeef",
        None,
        false,
        &reg,
        false,
        &crate::lazy_scroll::SsrRenderOptions::default(),
    )
    .expect("compile plain screen succeeds");
    let (plain_c1, _, _, _) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
        &plain_artifacts,
        "",
        "h",
        "{}",
        None,
        true,
        None,
        None,
        None,
        None,
        None,
        false,
        None,
        None,
        None,
        Some(&head_cfg),
        false,
    );
    assert!(
        plain_c1.contains("/_aether/scripts/plugins/notifications.deadbeef.js"),
        "Configured notifications policy must preload notifications plugin on all routes: {plain_c1}"
    );
}

#[test]
fn lazy_device_plugin_preloads_only_when_route_uses_device_apis() {
    let mut head_cfg = WebHeadConfig::default();
    head_cfg.plugins.insert(
        "device".to_string(),
        PluginDetails {
            load: "lazy".to_string(),
            hash: Some("dev12345".to_string()),
            ..Default::default()
        },
    );

    let reg = crate::css::FrozenAtomicRegistry::new(crate::css::CompilationMode::Production);
    let mut plain_screen = layout_rust_proto::UIScreen::new();
    let mut plain_root = layout_rust_proto::UINode::new();
    plain_root.set_id("root");
    plain_root.set_type(layout_rust_proto::NodeType::Stack);
    plain_screen.set_root(plain_root);
    let plain_artifacts = crate::html::entry::transcode_upb_screen_direct_with_parsed_state(
        &plain_screen,
        "/plain",
        "/_aether/styles/aether.css",
        "deadbeef",
        None,
        false,
        &reg,
        false,
        &crate::lazy_scroll::SsrRenderOptions::default(),
    )
    .expect("plain screen compiles");
    assert!(!plain_artifacts.has_feature("device"));
    let (plain_c1, _) = render_page_chunks(&plain_artifacts, true, &head_cfg);
    assert!(
        plain_c1
            .contains(r#""aether/plugins/device":"/_aether/scripts/plugins/device.dev12345.js""#),
        "Importmap must map aether/plugins/device: {plain_c1}"
    );
    assert!(
        !plain_c1.contains(
            r#"<link rel="modulepreload" href="/_aether/scripts/plugins/device.dev12345.js">"#
        ),
        "Plain screen must not preload lazy device plugin: {plain_c1}"
    );

    let mut share_screen = layout_rust_proto::UIScreen::new();
    let mut share_root = layout_rust_proto::UINode::new();
    share_root.set_id("root");
    share_root.set_type(layout_rust_proto::NodeType::Button);
    let mut act = layout_rust_proto::Action::new();
    act.set_trigger("onTap");
    let mut cmd = layout_rust_proto::Command::new();
    cmd.set_type(layout_rust_proto::CommandType::Share);
    let mut sp = layout_rust_proto::ShareParams::new();
    sp.set_title("Receipt");
    let mut sf = layout_rust_proto::ShareFile::new();
    sf.set_filename("receipt.pdf");
    sf.set_url("/api/receipt");
    sp.files_mut().push(sf);
    cmd.set_share_params(sp);
    act.commands_mut().push(cmd);
    share_root.actions_mut().push(act);
    share_screen.set_root(share_root);
    let share_artifacts = crate::html::entry::transcode_upb_screen_direct_with_parsed_state(
        &share_screen,
        "/receipt",
        "/_aether/styles/aether.css",
        "deadbeef",
        None,
        false,
        &reg,
        false,
        &crate::lazy_scroll::SsrRenderOptions::default(),
    )
    .expect("share screen compiles");
    assert!(share_artifacts.has_feature("device"));
    let (share_c1, _) = render_page_chunks(&share_artifacts, true, &head_cfg);
    assert!(
        share_c1.contains(
            r#"<link rel="modulepreload" href="/_aether/scripts/plugins/device.dev12345.js">"#
        ),
        "Route with Share command must modulepreload lazy device plugin: {share_c1}"
    );

    // Untrusted sandbox script calling Aether.share must also trigger preload.
    let mut sb_artifacts = plain_artifacts.clone();
    sb_artifacts.route_scripts.sandbox_js =
        Some("function s_1(){ Aether.share({ title: 'x' }); }".to_string());
    sb_artifacts.render_cache = Default::default();
    assert!(sb_artifacts.has_feature("device"));

    // Hook/script shims in page_js or sandbox_js (Alert.alert, useDialog, Aether.overlay,
    // useCameraPermissions, Camera.*) must trigger lazy device preload even without
    // Aether.dialog / COMMAND_TYPE_*.
    for snippet in [
        "function onTap() { Alert.alert('Saved'); }",
        "const dlg = useDialog('confirm');",
        "Aether.overlay.open('confirm');",
        "Aether?.overlay?.open?.('confirm');",
        "const [perm] = useCameraPermissions();",
        "Camera.requestCameraPermissionsAsync();",
        "impactAsync('light');",
        "setStringAsync('copied');",
    ] {
        let mut js_artifacts = plain_artifacts.clone();
        js_artifacts.route_scripts.page_js = snippet.to_string();
        js_artifacts.render_cache = Default::default();
        assert!(
            js_artifacts.has_feature("device"),
            "page_js snippet must trigger lazy device feature: {snippet}"
        );
        let (js_c1, _) = render_page_chunks(&js_artifacts, true, &head_cfg);
        assert!(
            js_c1.contains(
                r#"<link rel="modulepreload" href="/_aether/scripts/plugins/device.dev12345.js">"#
            ),
            "Route with {snippet} in page_js must modulepreload lazy device plugin"
        );
    }

    let mut sb_alert_artifacts = plain_artifacts.clone();
    sb_alert_artifacts.route_scripts.sandbox_js =
        Some("function s_2(){ Alert.alert('Notice'); }".to_string());
    sb_alert_artifacts.render_cache = Default::default();
    assert!(sb_alert_artifacts.has_feature("device"));

    // Plain HTML documentation prose mentioning Alert.alert / useDialog must not falsely preload.
    let mut prose_artifacts = plain_artifacts;
    prose_artifacts.shell_root_html =
        "<p>Use <code>Alert.alert</code> or <code>useDialog</code> in handlers.</p>".to_string();
    prose_artifacts.render_cache = Default::default();
    assert!(!prose_artifacts.has_feature("device"));
}

/// Renders `artifacts` as a full page (`standalone`) or an embedded fragment with `head_cfg`,
/// returning (head chunk, body chunk).
fn render_page_chunks(
    artifacts: &CanonicalLayoutArtifacts,
    standalone: bool,
    head_cfg: &WebHeadConfig,
) -> (String, String) {
    let (chunk1, chunk2, _, _) = build_aether_html_chunks_from_artifacts_with_bridge_and_config(
        artifacts,
        "",
        "h",
        "{}",
        None,
        standalone,
        None,
        None,
        None,
        None,
        None,
        false,
        None,
        None,
        None,
        Some(head_cfg),
        false,
    );
    (chunk1, chunk2)
}

#[test]
fn offline_worker_config_tag_and_manifest_link_render_on_full_pages_only() {
    let artifacts = CanonicalLayoutArtifacts {
        route: "/home".to_string(),
        lfh: "lfh_home".to_string(),
        page_title: "Home".to_string(),
        shell_root_html: "<div id=\"ae-root\">Home</div>".to_string(),
        ..Default::default()
    };
    let offline_tag = format!(
        "<script id=\"{}\" type=\"application/json\">{{\"service_worker\":true,\"pwa\":true}}</script>",
        aether_common::constants::ID_OFFLINE_CONFIG
    );
    let manifest_link = "<link rel=\"manifest\" href=\"/site.webmanifest\">";

    let enabled = WebHeadConfig {
        offline_config_json: aether_common::offline::OfflineWebConfig {
            service_worker: true,
            pwa: true,
            ..Default::default()
        }
        .page_json(),
        web_app_manifest: true,
        ..Default::default()
    };
    let (head, body) = render_page_chunks(&artifacts, true, &enabled);
    assert!(head.contains(manifest_link), "full page links the web app manifest: {head}");
    assert!(body.contains(&offline_tag), "full page carries the offline config: {body}");

    // A sandbox frame / embedded fragment never registers a worker.
    // (The id alone also appears in the inlined runtime, which reads the tag.)
    let tag_open = format!("<script id=\"{}\"", aether_common::constants::ID_OFFLINE_CONFIG);
    let (_, frag_body) = render_page_chunks(&artifacts, false, &enabled);
    assert!(
        !frag_body.contains(&tag_open),
        "fragment must not carry the offline config: {frag_body}"
    );

    // Not configured: neither tag.
    let (plain_head, plain_body) = render_page_chunks(&artifacts, true, &WebHeadConfig::default());
    assert!(!plain_head.contains("rel=\"manifest\""), "{plain_head}");
    assert!(!plain_body.contains(&tag_open), "{plain_body}");
}

/// `web.platform_style` (STATE_SEMANTICS.md §30.4): a pinned style is written on `<html>`;
/// `"auto"` and anything else leave it to the head script.
#[test]
fn platform_style_attr_pins_only_known_styles() {
    let with = |s: &str| WebHeadConfig { platform_style: s.to_string(), ..Default::default() };
    assert_eq!(with("material").platform_style_attr(), " data-ae-platform-style=\"material\"");
    assert_eq!(with("apple").platform_style_attr(), " data-ae-platform-style=\"apple\"");
    assert_eq!(with("auto").platform_style_attr(), "");
    assert_eq!(with("").platform_style_attr(), "");
    assert_eq!(with("\"><script>").platform_style_attr(), "");
}

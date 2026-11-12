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

//! Host elements through the whole pipeline: heading and phrasing tags as the SSR renders them,
//! typed fields, `dangerouslySetInnerHTML`, custom properties, `<Image>` metadata, `<Html>` embeds,
//! `useMedia`'s head script, a bound expression in a repeater, a printed helper's parentheses.
//!
//! Split out of `lib.rs`'s tests (Stage 2.2); a child of `crate::tests`, so
//! `use super::*` sees the crate root and the shared SSR helpers.
#![cfg(test)]

use super::*;

#[test]
fn heading_and_text_tags_render_as_their_html_elements() {
    let tsx = r#"
            import Aether from 'aether';
            export default function SemanticDemo() {
                return (
                    <Box id="container">
                        <h1>Heading 1</h1>
                        <h2>Heading 2</h2>
                        <h3>Heading 3</h3>
                        <h4>Heading 4</h4>
                        <h5>Heading 5</h5>
                        <h6>Heading 6</h6>
                        <p>This is a paragraph with <strong>bold</strong>, <em>italic</em>, <code>code</code>, <u>underline</u>, <s>strikethrough</s>, <small>small</small>, <mark>mark</mark>, <kbd>kbd</kbd>, <sub>sub</sub>, <sup>sup</sup>, and <br /> a line break.</p>
                        <blockquote>A wise quote</blockquote>
                        <hr />
                        <pre>Preformatted code block</pre>
                    </Box>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("TSX UPB compile failed");
    assert!(!pb_bytes.is_empty());

    let _screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes)
        .expect("Failed to parse UIScreen from pure UPB wire bytes");

    // Verify SSR single-pass produces pure semantic HTML tags
    let artifacts = ssr_artifacts(&pb_bytes, "/semantic");

    let html = &artifacts.shell_root_html;
    assert!(html.contains("<h1") && html.contains("Heading 1</h1>"), "HTML missing <h1>: {}", html);
    assert!(html.contains("<h2") && html.contains("Heading 2</h2>"), "HTML missing <h2>: {}", html);
    assert!(html.contains("<h3") && html.contains("Heading 3</h3>"), "HTML missing <h3>: {}", html);
    assert!(html.contains("<h4") && html.contains("Heading 4</h4>"), "HTML missing <h4>: {}", html);
    assert!(html.contains("<h5") && html.contains("Heading 5</h5>"), "HTML missing <h5>: {}", html);
    assert!(html.contains("<h6") && html.contains("Heading 6</h6>"), "HTML missing <h6>: {}", html);
    assert!(html.contains("<p") && html.contains("</p>"), "HTML missing <p: {}", html);
    assert!(
        html.contains("<strong") && html.contains("bold</strong>"),
        "HTML missing <strong>: {}",
        html
    );
    assert!(html.contains("<em") && html.contains("italic</em>"), "HTML missing <em>: {}", html);
    assert!(
        html.contains("<code") && html.contains("code</code>"),
        "HTML missing <code>: {}",
        html
    );
    assert!(html.contains("<u") && html.contains("underline</u>"), "HTML missing <u>: {}", html);
    assert!(
        html.contains("<s") && html.contains("strikethrough</s>"),
        "HTML missing <s>: {}",
        html
    );
    assert!(
        html.contains("<small") && html.contains("small</small>"),
        "HTML missing <small>: {}",
        html
    );
    assert!(
        html.contains("<mark") && html.contains("mark</mark>"),
        "HTML missing <mark>: {}",
        html
    );
    assert!(html.contains("<kbd") && html.contains("kbd</kbd>"), "HTML missing <kbd>: {}", html);
    assert!(html.contains("<sub") && html.contains("sub</sub>"), "HTML missing <sub>: {}", html);
    assert!(html.contains("<sup") && html.contains("sup</sup>"), "HTML missing <sup>: {}", html);
    assert!(html.contains("<br"), "HTML missing <br: {}", html);
    assert!(
        html.contains("<blockquote") && html.contains("A wise quote"),
        "HTML missing <blockquote>: {}",
        html
    );
    assert!(html.contains("<hr"), "HTML missing <hr: {}", html);
    assert!(
        html.contains("<pre") && html.contains("Preformatted code block</pre>"),
        "HTML missing <pre>: {}",
        html
    );
}

#[test]
fn test_strongly_typed_proto_fields_and_ssr_emission() {
    use aether_web_ssr::CompilerProfile;

    let tsx = r#"
            export default function App() {
                return (
                    <Box
                        id="hero"
                        title="Hero Section"
                        aria-label="Main Hero"
                        role="banner"
                        aria-hidden="false"
                        aria-expanded="true"
                        aria-live="polite"
                        dir="rtl"
                        data-test-id="hero-banner"
                    >
                        <time dateTime="2026-08-30">Today</time>
                        <blockquote cite="https://example.com/quote">A great quote</blockquote>
                    </Box>
                );
            }
        "#;
    let pb_bytes = lower::compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Permissive)
        .expect("Compilation failed");
    let screen =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("Failed to parse UIScreen");

    let root = screen.root();
    assert_eq!(root.id(), "hero");
    assert_eq!(root.node_title(), "Hero Section");
    assert_eq!(root.a11y_label(), "Main Hero");
    assert_eq!(root.a11y_role(), "banner");
    assert!(root.has_a11y_expanded());
    assert_eq!(root.a11y_expanded(), true);
    assert_eq!(root.a11y_live(), layout_rust_proto::A11YLiveMode::A11YLivePolite);
    assert_eq!(root.layout_style().layout_direction(), layout_rust_proto::LayoutDirection::Rtl);

    let time_node = root.children().get(0).unwrap();
    assert_eq!(time_node.date_time(), "2026-08-30");

    let bq_node = root.children().get(1).unwrap();
    assert_eq!(bq_node.cite_url(), "https://example.com/quote");

    // Verify SSR Transcoding
    let artifacts = ssr_artifacts(&pb_bytes, "/hero");

    let html = &artifacts.shell_root_html;
    assert!(html.contains("title=\"Hero Section\""), "HTML missing title: {}", html);
    assert!(html.contains("aria-label=\"Main Hero\""), "HTML missing aria-label: {}", html);
    assert!(html.contains("role=\"banner\""), "HTML missing role: {}", html);
    assert!(html.contains("aria-expanded=\"true\""), "HTML missing aria-expanded: {}", html);
    assert!(html.contains("aria-live=\"polite\""), "HTML missing aria-live: {}", html);
    assert!(html.contains("dir=\"rtl\""), "HTML missing dir: {}", html);
    assert!(html.contains("data-test-id=\"hero-banner\""), "HTML missing data-test-id: {}", html);
    assert!(
        html.contains("<time") && html.contains("datetime=\"2026-08-30\""),
        "HTML missing <time>: {}",
        html
    );
    assert!(
        html.contains("<blockquote") && html.contains("cite=\"https://example.com/quote\""),
        "HTML missing <blockquote>: {}",
        html
    );
}

#[test]
fn test_dangerously_set_inner_html() {
    use aether_web_ssr::CompilerProfile;

    let tsx = r#"
            export default function App() {
                return (
                    <Box id="raw_container" dangerouslySetInnerHTML={{ __html: "<p class='injected'>Raw HTML Content</p>" }} />
                );
            }
        "#;
    let pb_bytes = lower::compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Permissive)
        .expect("Compilation failed");
    let screen =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("Failed to parse UIScreen");

    let root = screen.root();
    assert_eq!(root.id(), "raw_container");
    assert_eq!(root.r#type(), layout_rust_proto::NodeType::Html);
    assert_eq!(root.html_source(), "<p class='injected'>Raw HTML Content</p>");

    // Verify SSR Transcoding
    let artifacts = ssr_artifacts(&pb_bytes, "/raw");

    assert!(
        artifacts.shell_root_html.contains("<iframe id=\"raw_container\"")
            && artifacts.shell_root_html.contains(
                "srcdoc=\"&lt;p class=&#39;injected&#39;&gt;Raw HTML Content&lt;/p&gt;\""
            ),
        "HTML missing injected iframe: {}",
        artifacts.shell_root_html
    );
}

#[test]
fn phrasing_tags_render_as_their_html_elements() {
    use aether_web_ssr::CompilerProfile;

    let tsx = r#"
            export default function App() {
                return (
                    <section id="content">
                        <article id="art">
                            <p>Here is <q>a quote</q> and <ins>inserted text</ins> and <data value="123">one-two-three</data>.</p>
                            <p><abbr title="World Health Organization">WHO</abbr> is a <dfn>definition</dfn>.</p>
                            <p>Variables <var>x</var> and sample output <samp>success</samp>.</p>
                            <ruby>漢 <rp>(</rp><rt>Kan</rt><rp>)</rp></ruby>
                            <p>BiDi: <bdi>User123</bdi> and <bdo dir="rtl">reversed</bdo></p>
                            <p>Word<wbr />Break</p>
                        </article>
                    </section>
                );
            }
        "#;
    let pb_bytes = lower::compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Permissive)
        .expect("Compilation failed");

    // Verify SSR Transcoding
    let artifacts = ssr_artifacts(&pb_bytes, "/phase2");

    let html = &artifacts.shell_root_html;
    assert!(
        html.contains("<section") && html.contains("</section>"),
        "HTML missing section: {}",
        html
    );
    assert!(
        html.contains("<article") && html.contains("</article>"),
        "HTML missing article: {}",
        html
    );
    assert!(html.contains("<q") && html.contains("a quote</q>"), "HTML missing q: {}", html);
    assert!(
        html.contains("<ins") && html.contains("inserted text</ins>"),
        "HTML missing ins: {}",
        html
    );
    assert!(
        html.contains("<data") && html.contains("one-two-three</data>"),
        "HTML missing data: {}",
        html
    );
    assert!(html.contains("<abbr") && html.contains("WHO</abbr>"), "HTML missing abbr: {}", html);
    assert!(
        html.contains("<dfn") && html.contains("definition</dfn>"),
        "HTML missing dfn: {}",
        html
    );
    assert!(html.contains("<var") && html.contains("x</var>"), "HTML missing var: {}", html);
    assert!(
        html.contains("<samp") && html.contains("success</samp>"),
        "HTML missing samp: {}",
        html
    );
    assert!(html.contains("<ruby") && html.contains("</ruby>"), "HTML missing ruby: {}", html);
    assert!(html.contains("<rt") && html.contains("Kan</rt>"), "HTML missing rt: {}", html);
    assert!(html.contains("<rp") && html.contains("</rp>"), "HTML missing rp: {}", html);
    assert!(html.contains("<bdi") && html.contains("User123</bdi>"), "HTML missing bdi: {}", html);
    assert!(html.contains("<bdo") && html.contains("reversed</bdo>"), "HTML missing bdo: {}", html);
    assert!(html.contains("<wbr"), "HTML missing wbr: {}", html);
}

#[test]
fn test_web_ssr_custom_properties_emission() {
    let tsx = r#"
            export default function TestCustomProps() {
                return (
                    <Box
                        popover="auto"
                        translate="no"
                        contentEditable="true"
                        spellCheck="false"
                        draggable="true"
                    >
                        Interactive Content
                    </Box>
                );
            }
        "#;

    let pb_bytes = lower::compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Permissive)
        .expect("Compilation failed");

    let artifacts = ssr_artifacts(&pb_bytes, "/custom");

    let html = &artifacts.shell_root_html;
    assert!(html.contains(" popover=\"auto\""), "HTML missing popover: {}", html);
    assert!(html.contains(" translate=\"no\""), "HTML missing translate: {}", html);
    assert!(html.contains(" contenteditable=\"true\""), "HTML missing contenteditable: {}", html);
    assert!(html.contains(" spellcheck=\"false\""), "HTML missing spellcheck: {}", html);
    assert!(html.contains(" draggable=\"true\""), "HTML missing draggable: {}", html);
}

#[test]
fn test_use_media_reaches_the_page_as_a_gated_head_script() {
    // End to end, because every other test on this feature checks one
    // link of the chain in isolation. The compiler carries the query on
    // the screen, SSR collects it into the artifacts, and the emitter
    // turns it into a head script -- and a break anywhere in between is
    // silent: the page still renders, it just renders every query as
    // unmatched forever, because nothing is listening.
    let tsx = r#"
            export default function Responsive() {
                const isWide = useMedia('(min-width: 768px)');
                return (
                    <Box id="root">
                        <Image id="hero" src={isWide ? '/wide.svg' : '/narrow.svg'} />
                    </Box>
                );
            }
        "#;
    let pb_bytes = lower::compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Permissive)
        .expect("Compilation failed");

    let builder =
        aether_web_ssr::AtomicStyleRegistry::new(aether_web_ssr::CompilationMode::Production);
    let registry = builder.freeze();
    let artifacts = aether_web_ssr::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/responsive",
        "/_aether/styles/aether.css",
        "testhash",
        "{}",
        false,
        &registry,
    )
    .expect("SSR transcode failed");

    // 1. The query survived the compiler and was collected by SSR, with the text intact -- that
    //    text is what `matchMedia` is handed.
    assert_eq!(
        artifacts.media_queries.len(),
        1,
        "the screen's useMedia should reach the artifacts"
    );
    let (key, query) = &artifacts.media_queries[0];
    assert_eq!(query, "(min-width: 768px)");
    assert!(key.starts_with("sys.media."), "unexpected derived key: {}", key);

    // 2. The emitter turned it into a script that configures that key.
    let script = aether_web_ssr::format_media_query_script(&artifacts);
    assert!(script.contains("window.__AE_MQ__="), "no query map emitted: {}", script);
    assert!(script.contains(key), "the emitted map should name the derived key: {}", script);
    assert!(script.contains("(min-width: 768px)"), "query text missing: {}", script);
    assert!(script.contains("matchMedia"), "the script body should be inlined: {}", script);

    // 3. The binding reads that key, so the script and the markup agree. If these two ever disagree
    //    the page silently never updates.
    assert!(
        artifacts.route_scripts.page_js.contains(key) || artifacts.shell_root_html.contains(key),
        "nothing on the page reads the key the script publishes"
    );

    // 4. And a page that asks for none of this pays nothing. This is the reason the script is not
    //    simply part of the runtime bundle.
    let plain_tsx = r#"
            export default function Plain() {
                return <Box id="root"><Text id="t">hello</Text></Box>;
            }
        "#;
    let plain_bytes =
        lower::compile_tsx_to_protobuf_with_profile(plain_tsx, CompilerProfile::Permissive)
            .expect("Compilation failed");
    let plain_artifacts = aether_web_ssr::transcode_protobuf_direct_single_pass(
        &plain_bytes,
        "/plain",
        "/_aether/styles/aether.css",
        "testhash",
        "{}",
        false,
        &registry,
    )
    .expect("SSR transcode failed");
    assert!(plain_artifacts.media_queries.is_empty());
    assert!(!plain_artifacts.needs_viewport);
    assert_eq!(
        aether_web_ssr::format_media_query_script(&plain_artifacts),
        "",
        "a page with no media query should ship no media query script"
    );
}

/// The image metadata cache is process-global, so this test keys its
/// entry by a file name no other test names and never clears the cache:
/// nothing it does is observable from a test running alongside it.
#[test]
fn image_metadata_cache_fills_dimensions_and_placeholder() {
    let entry = aether_web_ssr::ImageMetadataEntry {
        width: 1200,
        height: 800,
        aspect_ratio: 1.5,
        format: aether_web_ssr::ImageFormat::Png,
        placeholder: aether_web_ssr::generate_lqip_placeholder(1200, 800, None),
        srcset: "".to_string(),
        file_size: 12345,
        modified_secs: 1000,
    };
    aether_web_ssr::update_image_metadata_cache(Path::new("./hero-metadata-fixture.png"), entry);

    let tsx = r##"
            import heroImg from './hero-metadata-fixture.png';
            export default function ImageDemo() {
                return (
                    <Box id="container">
                        <Image id="img_imported" src={heroImg} priority />
                        <Image id="img_inlined" src="./hero-metadata-fixture.png" />
                        <Image id="img_no_ph" src="./hero-metadata-fixture.png" placeholder="none" />
                        <Image id="img_custom_ph" src="./hero-metadata-fixture.png" placeholder="#3b82f6" />
                    </Box>
                );
            }
        "##;

    let pb_bytes = compile_str(tsx).expect("TSX image compile failed");
    assert!(!pb_bytes.is_empty());

    let screen =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("Failed to parse UIScreen");

    // Verify priority preloaded
    let preloads: Vec<String> =
        screen.preload_images().iter().map(|s| s.to_str().unwrap().to_string()).collect();
    assert!(
        preloads.contains(&"./hero-metadata-fixture.png".to_string()),
        "preload_images missing ./hero-metadata-fixture.png: {:?}",
        preloads
    );

    let root = screen.root();
    assert_eq!(root.children().len(), 4);

    // 1. Imported image
    let img1 = root.children().get(0).unwrap();
    assert_eq!(img1.id(), "img_imported");
    assert_eq!(img1.r#type(), layout_rust_proto::NodeType::Image);
    assert_eq!(img1.url(), "./hero-metadata-fixture.png");
    assert_eq!(img1.image_width(), 1200);
    assert_eq!(img1.image_height(), 800);
    assert_eq!(img1.image_priority(), true);
    assert!(img1.image_placeholder().starts_with("data:image/svg+xml"));

    // 2. Inlined relative image
    let img2 = root.children().get(1).unwrap();
    assert_eq!(img2.id(), "img_inlined");
    assert_eq!(img2.url(), "./hero-metadata-fixture.png");
    assert_eq!(img2.image_width(), 1200);
    assert_eq!(img2.image_height(), 800);
    assert_eq!(img2.image_priority(), false);
    assert!(img2.image_placeholder().starts_with("data:image/svg+xml"));

    // 3. Explicitly disabled placeholder
    let img3 = root.children().get(2).unwrap();
    assert_eq!(img3.id(), "img_no_ph");
    assert_eq!(img3.image_placeholder(), "");

    // 4. Custom hex placeholder
    let img4 = root.children().get(3).unwrap();
    assert_eq!(img4.id(), "img_custom_ph");
    assert!(
        img4.image_placeholder().contains("%233b82f6"),
        "Custom placeholder missing hex color: {}",
        img4.image_placeholder()
    );

    // Verify SSR HTML output
    let artifacts = ssr_artifacts(&pb_bytes, "/image-demo");

    let html = &artifacts.shell_root_html;
    assert!(html.contains("width=\"1200\""), "HTML missing width: {}", html);
    assert!(html.contains("height=\"800\""), "HTML missing height: {}", html);
    assert!(html.contains("loading=\"eager\""), "HTML missing loading=eager: {}", html);
    assert!(html.contains("fetchpriority=\"high\""), "HTML missing fetchpriority=high: {}", html);
    assert!(
        html.contains(&format!("{}=\"data:image/svg+xml", ATTR_IMAGE_BLUR)),
        "HTML missing ae-image-blur: {}",
        html
    );
}

#[test]
fn test_html_static_child_and_url_canonicalization() {
    let tsx = r#"
            import Aether, { Html } from 'aether';
            export default function App() {
                return (
                    <Html id="html_view">
                        {`
                            <div id="wrapper">
                                <img src="./assets/logo.png" alt="Logo" />
                                <script src="../scripts/app.js"></script>
                            </div>
                        `}
                    </Html>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let res = lower::compile_tsx_with_sink(tsx, Path::new("app.tsx"), &mut sink);
    let pb = res.expect("Compilation of static <Html> child should succeed");
    let screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb).unwrap();
    let root = screen.root();
    let html_node = root.children().iter().find(|c| c.id() == "html_view").unwrap_or(root);
    assert_eq!(html_node.r#type(), layout_rust_proto::NodeType::Html);
    assert!(html_node.children().is_empty(), "Expected 0 child UINodes inside <Html>");
    let html_src = html_node.html_source().to_str().unwrap();
    assert!(
        html_src.contains("src=\"/jsx/assets/logo.png\"") || html_src.contains("/assets/logo.png"),
        "URL should be canonicalized: {}",
        html_src
    );
    // `html_source` is a typed field, so it must not also be mirrored into
    // either untyped map; see test_slice2_html_source_is_typed_only.
    assert!(
        !html_node.html_passthrough().contains_key("html_source")
            && !html_node.component_props().contains_key("html_source")
    );
    assert!(
        !html_node.html_passthrough().contains_key("srcdoc")
            && !html_node.component_props().contains_key("srcdoc")
    );
}

#[test]
fn test_html_dynamic_child_equivalence_with_srcdoc() {
    let tsx_child = r#"
            import Aether, { Html, useState } from 'aether';
            export default function App() {
                const [htmlContent, setHtmlContent] = useState("<p>Initial</p>");
                return (
                    <Html id="html_view">
                        {htmlContent}
                    </Html>
                );
            }
        "#;
    let mut sink1 = DiagnosticSink::new();
    let pb1 = lower::compile_tsx_with_sink(tsx_child, Path::new("app.tsx"), &mut sink1)
        .expect("Dynamic <Html> child compilation should succeed");
    let screen1 = aether_web_ssr::parse_upb_screen_from_bytes(&pb1).unwrap();
    let root1 = screen1.root();
    let html_node1 = root1.children().iter().find(|c| c.id() == "html_view").unwrap_or(root1);
    assert_eq!(html_node1.r#type(), layout_rust_proto::NodeType::Html);
    assert!(html_node1.children().is_empty(), "Expected 0 child UINodes inside dynamic <Html>");
    let binding1 = html_node1
        .state_bindings()
        .iter()
        .find(|b| aether_style_kv::effective_binding_key(*b) == "html_source");
    assert!(binding1.is_some(), "Expected StateBinding with key 'html_source'");

    let tsx_srcdoc = r#"
            import Aether, { Html, useState } from 'aether';
            export default function App() {
                const [htmlContent, setHtmlContent] = useState("<p>Initial</p>");
                return (
                    <Html id="html_view" srcdoc={htmlContent} />
                );
            }
        "#;
    let mut sink2 = DiagnosticSink::new();
    let pb2 = lower::compile_tsx_with_sink(tsx_srcdoc, Path::new("app.tsx"), &mut sink2)
        .expect("<Html srcdoc={...}> compilation should succeed");
    let screen2 = aether_web_ssr::parse_upb_screen_from_bytes(&pb2).unwrap();
    let root2 = screen2.root();
    let html_node2 = root2.children().iter().find(|c| c.id() == "html_view").unwrap_or(root2);
    let binding2 = html_node2
        .state_bindings()
        .iter()
        .find(|b| aether_style_kv::effective_binding_key(*b) == "html_source");
    assert!(binding2.is_some(), "Expected StateBinding with key 'html_source' on srcdoc");
}

#[test]
fn test_html_params_and_onmessage_bridge() {
    let tsx = r#"
            import Aether, { Html, useState } from 'aether';
            export default function App() {
                const [diagnostics, setDiagnostics] = useState([]);
                const [activeLine, setActiveLine] = useState(1);
                return (
                    <Html
                        id="code_viewer"
                        params={{
                            diagnostics: diagnostics,
                            scrollTo: activeLine,
                        }}
                        onMessage={(e) => console.log('Line selected:', e.data)}
                    >
                        {`<div id="editor"></div>`}
                    </Html>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = lower::compile_tsx_with_sink(tsx, Path::new("app.tsx"), &mut sink)
        .expect("<Html params=... onMessage=...> compilation should succeed");
    let screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb).unwrap();
    let root = screen.root();
    let html_node = root.children().iter().find(|c| c.id() == "code_viewer").unwrap_or(root);
    assert_eq!(html_node.r#type(), layout_rust_proto::NodeType::Html);
    assert!(html_node.children().is_empty());
    assert!(
        html_node.html_passthrough().get("params").is_none()
            && html_node.component_props().get("params").is_none()
    );
    let params_str = html_node.embed_params().to_str().unwrap();
    assert!(params_str.contains("diagnostics"));
    assert!(params_str.contains("scrollTo"));

    let params_binding = html_node
        .state_bindings()
        .iter()
        .find(|b| aether_style_kv::effective_binding_key(*b) == "params");
    assert!(params_binding.is_some(), "Expected StateBinding with key 'params'");

    let msg_action = html_node.actions().iter().find(|a| a.trigger() == "message");
    assert!(msg_action.is_some(), "Expected Action with trigger 'message'");
}

#[test]
fn test_html_rejects_jsx_element_children_with_ae1015() {
    let tsx = r#"
            import Aether, { Html } from 'aether';
            export default function BadApp() {
                return (
                    <Html id="bad_html">
                        <div className="editor">
                            <textarea />
                        </div>
                    </Html>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let res = lower::compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("bad_html.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    );
    assert!(res.is_err(), "Parity profile must reject invalid <Html> child elements");
    let diag = sink
        .diagnostics
        .iter()
        .find(|d| d.code == "AE1015")
        .expect("Expected AE1015 diagnostic for JSX element child in <Html>");
    assert_eq!(diag.severity, aether_web_ssr::DiagnosticSeverity::Error);
    assert_eq!(diag.title, "Invalid <Html> Child Element");
    assert!(
        diag.message.contains("JSX element 'div' is not supported inside <Html>"),
        "Unexpected message: {}",
        diag.message
    );
    assert!(
        diag.explanation.contains("renders an isolated iframe"),
        "Unexpected explanation: {}",
        diag.explanation
    );
    assert!(diag.suggested_fix.is_some(), "Expected suggested fix");
    assert_eq!(
        diag.doc_url.as_deref(),
        Some(aether_web_ssr::DiagnosticCode::InvalidHtmlChild.default_doc_url().as_str())
    );
    assert!(diag.span.line >= 4, "Line number should be accurate (found line {})", diag.span.line);
}

#[test]
fn test_arrow_function_object_literal_parentheses_preserved() {
    use layout_rust_proto::UIScreen;
    use protobuf::Parse;

    let tsx = r#"
            export default function App() {
                const transformLogs = (rawLogs: any[]) => {
                    return rawLogs.map((l: any, idx: number) => ({
                        id: idx,
                        message: l.msg
                    }));
                };
                return <Box id="root" />;
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Arrow object literal helper compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let script = &readable_js(screen.script_module().to_str().unwrap());
    assert!(
        script.contains("=> ({") || script.contains("=>({"),
        "Expected arrow function returning object literal to preserve outer parentheses in script_module, got:\n{}",
        script
    );
}

#[test]
fn test_derived_bound_expression_unwrapped_in_repeater() {
    use layout_rust_proto::{NodeType, UIScreen};
    use protobuf::Parse;

    let tsx = r#"
            import { useState } from '@aether/ui';
            export default function App() {
                const [items, setItems] = useState([{ title: 'Hello' }]);
                const [query, setQuery] = useState('');
                const filteredItems = items.filter((item: any) =>
                    item.title.toLowerCase().includes(query.toLowerCase())
                );
                return (
                    <Box id="root">
                        {(filteredItems || []).map((item: any) => (
                            <Text key={item.title}>{item.title}</Text>
                        ))}
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Derived repeater compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let each = screen.root().children().get(0).unwrap();
    assert_eq!(each.r#type(), NodeType::Each);
    assert_eq!(
        each.repeater().items_state_key().to_str().unwrap(),
        "items",
        "Expected derived local variable 'filteredItems' to unwrap to underlying state key 'items'"
    );
    assert!(
        each.repeater().has_filter(),
        "Expected derived local variable filter predicate to unwrap into RepeaterConfig.filter"
    );
    assert_eq!(each.repeater().filter().query_state_key().to_str().unwrap(), "query");
}

#[test]
fn test_static_inline_styled_runs_and_dynamic_fallback() {
    use aether_web_ssr::CompilerProfile;
    use layout_rust_proto::{NodeType, SemanticTag, UIScreen};
    use protobuf::Parse;

    let tsx = r#"
        import { useState, Platform } from '@aether/ui';
        export default function App() {
            const [name, setName] = useState('Aether');
            return (
                <div id="root">
                    <p id="static_para">
                        Trigger vibrations using <code>navigator.vibrate</code> or <strong><em>Haptics</em></strong> 🚀 <u>now</u>.
                    </p>
                    <p id="dynamic_para">
                        Running on <strong>{Platform.OS}</strong> for {name}
                    </p>
                </div>
            );
        }
    "#;
    let pb_bytes = lower::compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Permissive)
        .expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    let static_para = root.children().get(0).unwrap();
    assert_eq!(static_para.r#type(), NodeType::Text);
    assert_eq!(static_para.semantic_tag(), SemanticTag::P);
    assert_eq!(
        static_para.children().len(),
        0,
        "Static inline children must be folded into styled_runs without child UINodes"
    );
    assert_eq!(
        static_para.text_value().to_str().unwrap(),
        "Trigger vibrations using navigator.vibrate or Haptics \u{1f680} now."
    );
    assert_eq!(static_para.styled_runs().len(), 3);

    let run0 = static_para.styled_runs().get(0).unwrap();
    assert_eq!(run0.start_index(), 25);
    assert_eq!(run0.length(), 17);
    assert!(run0.monospace());
    assert_eq!(run0.semantic_tag(), SemanticTag::Code);

    let run1 = static_para.styled_runs().get(1).unwrap();
    assert_eq!(run1.start_index(), 46);
    assert_eq!(run1.length(), 7);
    assert_eq!(run1.weight(), 700);
    assert!(run1.italic());
    assert_eq!(run1.semantic_tag(), SemanticTag::Em);

    // 🚀 is 2 UTF-16 code units: 46 + 7 ("Haptics") + 1 (" ") + 2 ("🚀") + 1 (" ") = 57
    let run2 = static_para.styled_runs().get(2).unwrap();
    assert_eq!(run2.start_index(), 57);
    assert_eq!(run2.length(), 3);
    assert_eq!(run2.underline().to_str().unwrap(), "underline");
    assert_eq!(run2.semantic_tag(), SemanticTag::U);

    // Dynamic paragraph must fall back to child UINodes
    let dynamic_para = root.children().get(1).unwrap();
    assert_eq!(dynamic_para.styled_runs().len(), 0);
    assert!(dynamic_para.children().len() >= 2);

    // Verify Web SSR renders StyledRuns into inline HTML tags
    let artifacts = ssr_artifacts(&pb_bytes, "/styled_runs");
    let html = &artifacts.shell_root_html;
    assert!(
        html.contains("Trigger vibrations using <code>navigator.vibrate</code> or <em style=\"font-weight: 700\">Haptics</em> \u{1f680} <u>now</u>."),
        "SSR HTML did not render StyledRuns as expected: {}",
        html
    );
}

#[test]
fn test_inline_rich_text_runs_fold_handlers_images_and_line_styles() {
    use aether_web_ssr::CompilerProfile;
    use layout_rust_proto::{InlineAttachmentAlign, NodeType, TextDecorationStyle, UIScreen};
    use protobuf::Parse;

    let tsx = r#"
        import { useState } from '@aether/ui';
        export default function App() {
            const [count, setCount] = useState(0);
            return (
                <div id="root">
                    <p id="rich">
                        Hi <span onClick={() => setCount(count + 1)}
                            style={{ backgroundColor: '#e0e0ff', borderRadius: '8px' }}>@bob</span>{' '}
                        <img src="https://example.com/badge.png" alt="verified" width={14} height={14}
                            style={{ verticalAlign: 'middle' }} />{' '}
                        <span style={{ textDecoration: 'underline dotted',
                            fontVariationSettings: '"wght" 650, "wdth" 75' }}>more</span>
                    </p>
                </div>
            );
        }
    "#;
    let pb_bytes = lower::compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Permissive)
        .expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let para = screen.root().children().get(0).unwrap();
    assert_eq!(para.r#type(), NodeType::Text);
    assert_eq!(para.children().len(), 0, "the handler and the image fold into runs");
    assert_eq!(para.actions().len(), 0, "the handler lands on its run, not the node");
    assert_eq!(para.text_value().to_str().unwrap(), "Hi @bob \u{FFFC} more");

    let runs: Vec<_> = para.styled_runs().iter().collect();
    let mention = runs.iter().find(|r| r.start_index() == 3).expect("mention run");
    assert_eq!(mention.length(), 4);
    assert_eq!(mention.background_radius(), 8.0);
    assert_eq!(mention.actions().len(), 1);
    assert_eq!(mention.actions().get(0).unwrap().trigger().to_str().unwrap(), "onClick");
    assert!(mention.actions().get(0).unwrap().commands().len() > 0, "typed commands");

    let badge = runs.iter().find(|r| r.start_index() == 8).expect("attachment run");
    assert_eq!(badge.length(), 1);
    assert_eq!(badge.attachment().url().to_str().unwrap(), "https://example.com/badge.png");
    assert_eq!(badge.attachment().alt().to_str().unwrap(), "verified");
    assert_eq!(badge.attachment().width().dp(), 14.0);
    assert_eq!(badge.attachment().height().dp(), 14.0);
    assert_eq!(badge.attachment().align(), InlineAttachmentAlign::Center);

    let more = runs.iter().find(|r| r.start_index() == 10).expect("decorated run");
    assert_eq!(more.length(), 4);
    assert_eq!(more.decoration_style(), TextDecorationStyle::Dotted);
    let axes: Vec<(String, f32)> = more
        .font_variations()
        .iter()
        .map(|a| (a.tag().to_str().unwrap().to_string(), a.value()))
        .collect();
    assert_eq!(axes, vec![("wght".to_string(), 650.0), ("wdth".to_string(), 75.0)]);
}

#[test]
fn test_node_rich_text_style_keys() {
    use aether_web_ssr::CompilerProfile;
    use layout_rust_proto::{TextTruncation, UIScreen};
    use protobuf::Parse;

    let tsx = r#"
        export default function App() {
            return (
                <div id="root">
                    <p style={{ maxLines: 1, textTruncation: 'middle', autoSize: '12px 20px' }}>
                        A long title
                    </p>
                </div>
            );
        }
    "#;
    let pb_bytes = lower::compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Permissive)
        .expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let style = screen.root().children().get(0).unwrap().layout_style().text_style();
    assert_eq!(style.truncation(), TextTruncation::Middle);
    assert_eq!(style.auto_size().min_font_size().dp(), 12.0);
    assert_eq!(style.auto_size().max_font_size().dp(), 20.0);
}

#[test]
fn test_platform_os_and_platform_select_lowering() {
    use aether_web_ssr::CompilerProfile;
    use layout_rust_proto::{StyleField, UIScreen};
    use protobuf::Parse;

    let tsx = r#"
        import { Platform, View, Text, useMedia } from '@aether/ui';
        export default function App() {
            const isIos = useMedia('(platform: ios)');
            return (
                <View
                    id="root"
                    style={[
                        { paddingTop: 8 },
                        Platform.select({
                            ios: { paddingTop: 20, borderRadius: 24 },
                            android: { paddingTop: 12 },
                            default: { paddingTop: 16, borderRadius: 8 },
                        }),
                    ]}
                >
                    <Text id="os_label">{Platform.OS}</Text>
                    <Text id="val_label">
                        {Platform.select({ ios: 'Cupertino', android: 'Material', default: 'Web' })}
                    </Text>
                    <Text id="media_label">{isIos ? 'ios-media' : 'other-media'}</Text>
                    {Platform.select({
                        ios: <Text id="ios_branch">iOS Only</Text>,
                        default: <Text id="default_branch">Fallback</Text>,
                    })}
                    {Platform.select({
                        ios: <Text id="ios_only_undef_default">Glass</Text>,
                        default: undefined,
                    })}
                </View>
            );
        }
    "#;
    let pb_bytes = lower::compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Permissive)
        .expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    // 1. Style position: paddingTop and borderRadius bound over `sys.platform`
    assert!(
        root.style_overrides().iter().any(|o| o.field() == StyleField::PaddingTop),
        "expected PaddingTop style_override from Platform.select"
    );
    assert!(
        root.style_overrides().iter().any(|o| o.field() == StyleField::BorderRadius),
        "expected BorderRadius style_override from Platform.select"
    );

    // 2. Platform.OS lowers directly to IdentExpr("sys.platform")
    let os_node = root.children().get(0).unwrap();
    let os_binding = os_node.state_bindings().get(0).unwrap();
    assert_eq!(os_binding.ast().ident_expr().name().to_str().unwrap(), "sys.platform");

    // 3. Platform.select in value position lowers to ternary over `sys.platform`
    let val_node = root.children().get(1).unwrap();
    let val_binding = val_node.state_bindings().get(0).unwrap();
    assert_eq!(val_binding.ast().call_expr().function().to_str().unwrap(), "_?_:_");

    // 4. useMedia('(platform: ios)') registers a media query whose fallback compares sys.platform
    //    == PLATFORM_IOS (1)
    assert_eq!(screen.media_queries().len(), 1);
    let mq = screen.media_queries().get(0).unwrap();
    assert_eq!(mq.fallback().call_expr().function().to_str().unwrap(), "_==_");
    assert_eq!(
        mq.fallback().call_expr().args().get(0).unwrap().ident_expr().name().to_str().unwrap(),
        "sys.platform"
    );
    assert_eq!(
        mq.fallback().call_expr().args().get(1).unwrap().const_expr().int64_value(),
        i32::from(layout_rust_proto::Platform::Ios) as i64
    );

    // 5. Platform.select in JSX child position emits both branches guarded by sys.platform, and
    //    `default: undefined` emits no trailing node.
    assert_eq!(root.children().len(), 6);
    let ios_branch = root.children().get(3).unwrap();
    let def_branch = root.children().get(4).unwrap();
    let undef_branch = root.children().get(5).unwrap();
    assert_eq!(ios_branch.id().to_str().unwrap(), "ios_branch");
    assert_eq!(def_branch.id().to_str().unwrap(), "default_branch");
    assert_eq!(undef_branch.id().to_str().unwrap(), "ios_only_undef_default");
    assert!(ios_branch
        .state_bindings()
        .iter()
        .any(|b| aether_style_kv::effective_binding_key(b) == "conditional_render"));
    assert!(def_branch
        .state_bindings()
        .iter()
        .any(|b| aether_style_kv::effective_binding_key(b) == "conditional_render"));
    assert!(undef_branch
        .state_bindings()
        .iter()
        .any(|b| aether_style_kv::effective_binding_key(b) == "conditional_render"));
}

/// The index variable of the first list (`Each`) in compiled `pb_bytes`.
fn first_list_index_var(pb_bytes: &[u8]) -> Option<String> {
    use layout_rust_proto::{NodeType, UINodeView, UIScreen};
    use protobuf::Parse;
    fn walk(node: UINodeView<'_>) -> Option<String> {
        if node.r#type() == NodeType::Each {
            return Some(node.repeater().index_variable_name().to_str().unwrap().to_string());
        }
        node.children().iter().find_map(walk)
    }
    walk(UIScreen::parse(pb_bytes).expect("a screen").root())
}

#[test]
fn keyed_table_rows_render_as_plain_table_markup() {
    // A keyed table list, as js-framework-benchmark writes it. Its rows must
    // be the table markup an author wrote: table layout (no flex stack
    // classes), the list's key, no index the callback does not declare, no
    // auto ids repeated on every row, no `<span>` inside a text cell and no
    // role a table element already has.
    let tsx = r#"
        export default function Rows() {
            const [rows, setRows] = useState([{ id: 1, label: 'a' }, { id: 2, label: 'b' }]);
            const [selected, setSelected] = useState(0);
            return (
                <table className="table">
                    <tbody id="tbody">
                        {rows.map((row) => (
                            <tr key={row.id} className={row.id === selected ? 'danger' : ''}>
                                <td className="col-md-1">{row.id}</td>
                                <td className="col-md-4"><a onClick={() => setSelected(row.id)}>{row.label}</a></td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("keyed table compiles");
    assert_eq!(first_list_index_var(&pb_bytes).as_deref(), Some(""));

    let artifacts = ssr_artifacts(&pb_bytes, "/rows");
    let html = &artifacts.shell_root_html;
    let tpl_start = html.find("<template").expect("a row template");
    let template = &html[tpl_start..html[tpl_start..].find("</template>").unwrap() + tpl_start];
    assert!(template.contains(r#"ae-as="row" ae-key="row.id""#), "{template}");
    assert!(!template.contains("ae-index-as"), "{template}");
    for flex in ["ae-stack", "ae-row", "ae-col"] {
        assert!(!html.contains(flex), "a table part got {flex}: {html}");
    }
    let rows = &template[template.find('>').unwrap() + 1..];
    assert!(!rows.contains(" id=\""), "a row element kept an auto id: {template}");
    assert!(template.contains(r#"<td class="col-md-1"><!--ae-s:"#), "{template}");
    assert!(!template.contains("<span"), "{template}");
    for role in [r#"role="table""#, r#"role="rowgroup""#, r#"role="row""#, r#"role="cell""#] {
        assert!(!html.contains(role), "{role}: {html}");
    }
    // An authored id outside the rows stays.
    assert!(html.contains(r#"<tbody id="tbody""#), "{html}");
}

#[test]
fn a_list_callback_that_declares_an_index_still_binds_it() {
    let tsx = r#"
        export default function Rows() {
            const [rows, setRows] = useState(['a', 'b']);
            return <ul>{rows.map((row, i) => <li key={i}>{i}: {row}</li>)}</ul>;
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("indexed list compiles");
    assert_eq!(first_list_index_var(&pb_bytes).as_deref(), Some("i"));
    let html = ssr_artifacts(&pb_bytes, "/rows").shell_root_html;
    assert!(html.contains(r#"ae-index-as="i""#), "{html}");
}

/// The script module of compiled `pb_bytes`.
fn script_module_of(pb_bytes: &[u8]) -> String {
    use layout_rust_proto::UIScreen;
    use protobuf::Parse;
    UIScreen::parse(pb_bytes).expect("a screen").script_module().to_str().map(readable_js).unwrap()
}

#[test]
fn a_script_module_carries_only_the_react_native_shims_it_names() {
    // A handler that loops cannot lower to typed commands, so it ships in the
    // script module; it names no React Native API.
    let plain = r#"
        export default function Rows() {
            const [rows, setRows] = useState([]);
            const [nextId, setNextId] = useState(1);
            const fill = () => {
                const data = [];
                for (let i = 0; i < 1000; i++) data.push({ id: nextId + i });
                setNextId(nextId + 1000);
                setRows(data);
            };
            return <button onClick={fill}>Fill</button>;
        }
    "#;
    let module = script_module_of(&compile_str(plain).expect("plain module compiles"));
    assert!(module.contains("const Aether = g.Aether;"), "the prelude head stays: {module}");
    for shim in
        ["const StyleSheet", "const Platform", "const useWindowDimensions", "const CameraView"]
    {
        assert!(!module.contains(shim), "{shim} shipped unnamed: {module}");
    }
    // So nothing in the module looks like camera or viewport use to the
    // renderer, which searches it for those names.
    assert!(
        !module.contains("viewportWidth") && !module.contains("useCameraPermissions"),
        "{module}"
    );

    // Naming `Platform` brings its shim and the helpers it uses, nothing else.
    let platform = r#"
        export default function Rows() {
            const [rows, setRows] = useState([]);
            const [nextId, setNextId] = useState(1);
            const fill = () => {
                const data = [];
                for (let i = 0; i < 1000; i++) data.push({ id: nextId + i, os: Platform.OS });
                setNextId(nextId + 1000);
                setRows(data);
            };
            return <button onClick={fill}>Fill</button>;
        }
    "#;
    let module = script_module_of(&compile_str(platform).expect("platform module compiles"));
    for shim in ["const Platform", "const _plat", "const __ae_platform_select"] {
        assert!(module.contains(shim), "{shim} missing: {module}");
    }
    for shim in
        ["const StyleSheet", "const useWindowDimensions", "const CameraView", "const Haptics"]
    {
        assert!(!module.contains(shim), "{shim} shipped unnamed: {module}");
    }
}

#[test]
fn a_state_value_read_in_a_loop_is_read_once() {
    // `nextId` is read on every iteration and written after the loop. In
    // React it is one value for the whole call; one store read gives that
    // value and replaces one read per row.
    let tsx = r#"
        export default function Rows() {
            const [rows, setRows] = useState([]);
            const [nextId, setNextId] = useState(1);
            const fill = () => {
                const data = [];
                for (let i = 0; i < 1000; i++) data.push({ id: nextId + i });
                setNextId(nextId + 1000);
                setRows(data);
            };
            return <button onClick={fill}>Fill</button>;
        }
    "#;
    let module = script_module_of(&compile_str(tsx).expect("loop module compiles"));
    assert_eq!(module.matches(r#"Aether.read("nextId")"#).count(), 1, "{module}");
    assert!(module.contains(r#"const __ae_snap_nextId = Aether.read("nextId");"#), "{module}");
    assert!(module.contains("id: __ae_snap_nextId + i"), "{module}");
}

#[test]
fn only_an_unclassed_table_gets_the_default_table_class() {
    let tsx = r#"
        export default function Tables() {
            return (
                <div>
                    <table><tbody><tr><td>plain</td></tr></tbody></table>
                    <table className="table"><tbody><tr><td>styled</td></tr></tbody></table>
                </div>
            );
        }
    "#;
    let html = ssr_artifacts(&compile_str(tsx).expect("tables compile"), "/tables").shell_root_html;
    assert_eq!(html.matches("ae-table").count(), 1, "{html}");
    assert!(html.contains(r#"<table class="ae-table">"#), "{html}");
    assert!(html.contains(r#"<table class="table">"#), "{html}");
}

/// A chip's selected state reaches the served page as the ARIA a client and
/// assistive technology read: `aria-pressed` on a pressable chip, `aria-selected`
/// on a plain one, static or bound (rendered with the initial state).
#[test]
fn chip_selected_renders_aria_pressed_and_selected() {
    let tsx = r#"
        export default function App() {
            const [on, setOn] = useState(true);
            return (
                <HStack>
                    <Chip id="toggle" selected onClick={() => setOn(!on)}>Toggle</Chip>
                    <Chip id="plain" selected>Tag</Chip>
                    <Chip id="bound_toggle" selected={on} onClick={() => setOn(!on)}>Bound</Chip>
                    <Chip id="bound_plain" selected={on}>Bound tag</Chip>
                </HStack>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("compile failed");
    let html = ssr_artifacts(&pb_bytes, "/chips").shell_root_html;
    let tag_of = |id: &str| -> String {
        let at = html.find(&format!("id=\"{id}\"")).unwrap_or_else(|| panic!("no {id} in {html}"));
        let start = html[..at].rfind('<').unwrap();
        let end = at + html[at..].find('>').unwrap();
        html[start..=end].to_string()
    };
    assert!(tag_of("toggle").contains("aria-pressed=\"true\""), "{}", tag_of("toggle"));
    assert!(tag_of("plain").contains("aria-selected=\"true\""), "{}", tag_of("plain"));
    assert!(tag_of("bound_toggle").contains("aria-pressed=\"true\""), "{}", tag_of("bound_toggle"));
    assert!(tag_of("bound_plain").contains("aria-selected=\"true\""), "{}", tag_of("bound_plain"));
}

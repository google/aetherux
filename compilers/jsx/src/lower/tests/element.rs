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

//! Element lowering: host elements and their node types, semantic tags and roles, JSX variables and
//! fragments, render conditions, repeaters and list filters, tables, SVG.
//!
//! Split out of `lower/tests.rs` (Stage 2.2); a child of that module, so
//! `use super::*` sees the compiler's private items and the shared helpers.
#![cfg(test)]

use super::*;

#[test]
fn test_first_class_link_and_anchor_lowering() {
    let tsx = r#"
            export default function NavigationDemo() {
                return (
                    <Box>
                        {/* Inline Text Link */}
                        <a href="/overview" prefetch="hover">Overview</a>

                        {/* Block Container Link */}
                        <Link href="/card" target="_blank" rel="noopener noreferrer" replace={true}>
                            <Box style={{ padding: 12 }}>
                                <Text>Open Card</Text>
                            </Box>
                        </Link>
                    </Box>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 2);

    // 1. Inline <a> element -> NodeType::Text
    let inline_a = root.children().get(0).unwrap();
    assert_eq!(inline_a.r#type(), layout_rust_proto::NodeType::Text);
    assert_eq!(inline_a.url().to_str().unwrap(), "/overview");
    assert_eq!(inline_a.a11y_role().to_str().unwrap(), "link");
    assert_eq!(inline_a.semantic_tag(), SemanticTag::A);
    assert_eq!(inline_a.text_value().to_str().unwrap(), "Overview");
    assert_eq!(inline_a.prefetch_strategy(), layout_rust_proto::PrefetchStrategy::Hover);
    assert_eq!(inline_a.actions().len(), 1);
    let click_act = inline_a.actions().get(0).unwrap();
    assert_eq!(click_act.trigger().to_str().unwrap(), TRIGGER_CLICK);
    assert_eq!(click_act.commands().len(), 1);
    let cmd = click_act.commands().get(0).unwrap();
    assert_eq!(cmd.r#type(), layout_rust_proto::CommandType::Navigate);
    assert_eq!(cmd.navigate_params().screen_id().to_str().unwrap(), "/overview");

    // 2. Block <Link> element -> NodeType::Box
    let block_link = root.children().get(1).unwrap();
    assert_eq!(block_link.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(block_link.url().to_str().unwrap(), "/card");
    assert_eq!(block_link.a11y_role().to_str().unwrap(), "link");
    assert_eq!(block_link.semantic_tag(), SemanticTag::A);
    assert_eq!(block_link.target_context(), layout_rust_proto::TargetContext::New);
    assert_eq!(block_link.link_relations().to_str().unwrap(), "noopener noreferrer");
    assert!(block_link.replaces_history_entry());
    assert_eq!(block_link.children().len(), 1);
    // Opens in a new context: the typed fields alone, no `Navigate` to
    // pre-empt them on the clients (#27).
    assert_eq!(block_link.actions().len(), 0);
}

#[test]
fn test_a_link_that_opens_in_a_new_context_navigates_only_through_its_typed_fields() {
    // A `Navigate` synthesised beside `target_context = NEW` pre-empts the
    // clients' typed link path (iOS, Android's generic nodes) or doubles it
    // (Android's Button), so `NEW` was ignored. The synthesis is skipped for
    // `_blank` and for a download; `_self` and a plain link keep it.
    let tsx = r#"
            export default function Links() {
                return (
                    <Box id="root">
                        <a id="blank" href="https://example.com" target="_blank" rel="noopener">Out</a>
                        <a id="self" href="/x" target="_self">Here</a>
                        <a id="plain" href="/y">Plain</a>
                        <a id="download" href="/report.pdf" download>Report</a>
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("links.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let blank = root.children().get(0).unwrap();
    assert_eq!(blank.target_context(), layout_rust_proto::TargetContext::New);
    assert_eq!(blank.url().to_str().unwrap(), "https://example.com");
    assert_eq!(blank.actions().len(), 0);
    for (index, url) in [(1, "/x"), (2, "/y")] {
        let link = root.children().get(index).unwrap();
        assert_eq!(link.actions().len(), 1, "{url}");
        let cmd = link.actions().get(0).unwrap().commands().get(0).unwrap();
        assert_eq!(cmd.r#type(), layout_rust_proto::CommandType::Navigate);
        assert_eq!(cmd.navigate_params().screen_id().to_str().unwrap(), url);
    }
    let download = root.children().get(3).unwrap();
    assert!(download.has_download_filename());
    assert_eq!(download.actions().len(), 0);
    assert!(crate::screen_invariant_violations(&screen).is_empty());
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1075"), "{:?}", sink.diagnostics());
}

#[test]
fn test_a_navigating_handler_on_a_new_context_link_is_reported() {
    // The author's own `Navigate` on a `_blank` link is not synthesised, so
    // it stays -- and breaks the same invariant. AE1075, a warning: parity
    // ships it, the invariant check lists the node.
    let tsx = r#"
            export default function Links() {
                const router = useRouter();
                return (
                    <Box id="root">
                        <a id="docs" href="/docs" target="_blank" onClick={() => router.push("/elsewhere")}>Docs</a>
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("links.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let warnings: Vec<&AetherDiagnostic> =
        sink.diagnostics().iter().filter(|d| d.code == "AE1075").collect();
    assert_eq!(warnings.len(), 1, "{:#?}", sink.diagnostics());
    assert_eq!(warnings[0].severity, DiagnosticSeverity::Warning);
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(
        crate::screen_invariant_violations(&screen),
        vec!["node `docs` has target_context NEW and a Navigate command".to_string()]
    );
}

#[test]
fn sectioning_elements_lower_to_boxes_with_semantic_tag_and_role() {
    let tsx = r#"
            export default function StructuralDemo() {
                return (
                    <main>
                        <header>
                            <nav>
                                <a href="/">Home</a>
                            </nav>
                        </header>
                        <section>
                            <hgroup>
                                <h1>Title</h1>
                                <h2>Subtitle</h2>
                            </hgroup>
                            <article>
                                <p>Article body</p>
                            </article>
                            <aside>
                                <search>
                                    <input type="search" placeholder="Search..." />
                                </search>
                            </aside>
                        </section>
                        <footer>
                            <address>
                                <span>Contact info</span>
                            </address>
                        </footer>
                    </main>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    // <main>
    assert_eq!(root.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(root.a11y_role().to_str().unwrap(), "main");
    assert_eq!(root.semantic_tag(), SemanticTag::Main);

    // Children of <main>: <header>, <section>, <footer>
    assert_eq!(root.children().len(), 3);

    let header = root.children().get(0).unwrap();
    assert_eq!(header.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(header.a11y_role().to_str().unwrap(), "header");
    assert_eq!(header.semantic_tag(), SemanticTag::Header);

    let nav = header.children().get(0).unwrap();
    assert_eq!(nav.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(nav.a11y_role().to_str().unwrap(), "navigation");
    assert_eq!(nav.semantic_tag(), SemanticTag::Nav);

    let section = root.children().get(1).unwrap();
    assert_eq!(section.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(section.a11y_role().to_str().unwrap(), "region");
    assert_eq!(section.semantic_tag(), SemanticTag::Section);

    let hgroup = section.children().get(0).unwrap();
    assert_eq!(hgroup.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(hgroup.a11y_role().to_str().unwrap(), "group");
    assert_eq!(hgroup.semantic_tag(), SemanticTag::Hgroup);

    let article = section.children().get(1).unwrap();
    assert_eq!(article.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(article.a11y_role().to_str().unwrap(), "article");
    assert_eq!(article.semantic_tag(), SemanticTag::Article);

    let aside = section.children().get(2).unwrap();
    assert_eq!(aside.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(aside.a11y_role().to_str().unwrap(), "complementary");
    assert_eq!(aside.semantic_tag(), SemanticTag::Aside);

    let search = aside.children().get(0).unwrap();
    assert_eq!(search.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(search.a11y_role().to_str().unwrap(), "search");
    assert_eq!(search.semantic_tag(), SemanticTag::Search);

    let footer = root.children().get(2).unwrap();
    assert_eq!(footer.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(footer.a11y_role().to_str().unwrap(), "contentinfo");
    assert_eq!(footer.semantic_tag(), SemanticTag::Footer);

    let address = footer.children().get(0).unwrap();
    assert_eq!(address.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(address.a11y_role().to_str().unwrap(), "group");
    assert_eq!(address.semantic_tag(), SemanticTag::Address);
}

#[test]
fn list_elements_lower_to_stacks_with_list_roles_and_markers() {
    let tsx = r##"
            export default function ListDemo() {
                return (
                    <Box id="container">
                        <ul id="unordered-list">
                            <li id="item-1">Item 1</li>
                            <li id="item-2" value={5}>Item 2</li>
                        </ul>
                        <ol id="ordered-list" start={3} reversed={true} type="a">
                            <li id="ol-item-1">Ordered Item 1</li>
                        </ol>
                        <dl id="def-list">
                            <dt id="def-term">Term</dt>
                            <dd id="def-desc">Description</dd>
                        </dl>
                    </Box>
                );
            }
        "##;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 3);

    // 1. Unordered List (ul) -> Stack (list)
    let ul = root.children().get(0).unwrap();
    assert_eq!(ul.r#type(), layout_rust_proto::NodeType::Stack);
    assert_eq!(ul.a11y_role().to_str().unwrap(), "list");
    assert_eq!(ul.semantic_tag(), SemanticTag::Ul);
    assert_eq!(ul.children().len(), 2);

    let li1 = ul.children().get(0).unwrap();
    assert_eq!(li1.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(li1.a11y_role().to_str().unwrap(), "listitem");
    assert_eq!(li1.semantic_tag(), SemanticTag::Li);

    let li2 = ul.children().get(1).unwrap();
    assert_eq!(li2.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(li2.a11y_role().to_str().unwrap(), "listitem");
    assert_eq!(li2.semantic_tag(), SemanticTag::Li);
    assert_eq!(li2.html_passthrough().get("value").unwrap().string_value().to_str().unwrap(), "5");

    // 2. Ordered List (ol) -> Stack (list)
    let ol = root.children().get(1).unwrap();
    assert_eq!(ol.r#type(), layout_rust_proto::NodeType::Stack);
    assert_eq!(ol.a11y_role().to_str().unwrap(), "list");
    assert_eq!(ol.semantic_tag(), SemanticTag::Ol);
    // Tier 12: start / reversed / type are typed now, not passed through.
    assert!(ol.has_list_marker());
    assert!(ol.list_marker().has_start());
    assert_eq!(ol.list_marker().start(), 3);
    assert!(ol.list_marker().reversed());
    assert_eq!(ol.list_marker().style(), layout_rust_proto::ListMarkerStyle::LowerAlpha);
    // ... and they must not also linger in either untyped map, because a
    // duplicate write is what made these attributes look supported on
    // mobile while being silently dropped there.
    for key in ["start", "reversed", "type"] {
        assert!(!ol.html_passthrough().contains_key(key), "{} leaked into html_passthrough", key);
        assert!(!ol.component_props().contains_key(key), "{} leaked into component_props", key);
    }

    let ol_li = ol.children().get(0).unwrap();
    assert_eq!(ol_li.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(ol_li.a11y_role().to_str().unwrap(), "listitem");
    assert_eq!(ol_li.semantic_tag(), SemanticTag::Li);

    // 3. Definition List (dl) -> Stack (list)
    let dl = root.children().get(2).unwrap();
    assert_eq!(dl.r#type(), layout_rust_proto::NodeType::Stack);
    assert_eq!(dl.a11y_role().to_str().unwrap(), "list");
    assert_eq!(dl.semantic_tag(), SemanticTag::Dl);

    let dt = dl.children().get(0).unwrap();
    assert_eq!(dt.r#type(), layout_rust_proto::NodeType::Text);
    assert_eq!(dt.a11y_role().to_str().unwrap(), "term");
    assert_eq!(dt.semantic_tag(), SemanticTag::Dt);

    let dd = dl.children().get(1).unwrap();
    assert_eq!(dd.r#type(), layout_rust_proto::NodeType::Text);
    assert_eq!(dd.a11y_role().to_str().unwrap(), "definition");
    assert_eq!(dd.semantic_tag(), SemanticTag::Dd);
}

/// A `<picture>`'s `<source>`s land on its `<img>` as `image_sources`, in order, and never
/// become boxes; each `media` is registered like a `useMedia` query.
#[test]
fn picture_sources_become_image_sources_on_the_img() {
    let tsx = r##"
            export default function Hero() {
                return (
                    <picture id="pic">
                        <source media="(min-width: 900px)" srcSet="/wide.avif" type="image/avif" />
                        <source media="(min-width: 900px)" srcSet="/wide.webp 1x, /wide@2x.webp 2x" type="image/webp" sizes="100vw" />
                        <img id="hero" src="/narrow.jpg" alt="Hero" />
                    </picture>
                );
            }
        "##;
    let mut sink = DiagnosticSink::new();
    let pb_bytes = compile_tsx_with_sink(tsx, Path::new("hero.tsx"), &mut sink)
        .unwrap_or_else(|e| panic!("{e:?}\n{}", sink.to_text()));
    assert!(sink.diagnostics().is_empty(), "{}", sink.to_text());
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let pic = screen.root();
    assert_eq!(pic.semantic_tag(), SemanticTag::Picture);
    assert_eq!(pic.children().len(), 1, "no <source> boxes");
    let img = pic.children().get(0).unwrap();
    assert_eq!(img.r#type(), layout_rust_proto::NodeType::Image);
    let sources: Vec<(String, String, String, String)> = img
        .image_sources()
        .iter()
        .map(|s| {
            (
                s.media().to_str().unwrap().to_string(),
                s.srcset().to_str().unwrap().to_string(),
                s.r#type().to_str().unwrap().to_string(),
                s.sizes().to_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        sources,
        [
            ("(min-width: 900px)".into(), "/wide.avif".into(), "image/avif".into(), String::new()),
            (
                "(min-width: 900px)".into(),
                "/wide.webp 1x, /wide@2x.webp 2x".into(),
                "image/webp".into(),
                "100vw".into()
            ),
        ]
    );
    let keys: Vec<String> =
        screen.media_queries().iter().map(|m| m.key().to_str().unwrap().to_string()).collect();
    assert_eq!(keys, [crate::expr::lower::media_query_state_key("(min-width: 900px)")]);
}

/// AE1085: a `<source>` whose attributes are not static, or that has no `srcSet`, is dropped
/// with a warning; the `<img>` still renders.
#[test]
fn a_picture_source_that_cannot_be_an_image_source_is_ae1085() {
    let tsx = r##"
            export default function Hero() {
                const [wide, setWide] = useState("/w.webp");
                return (
                    <picture id="pic">
                        <source media="(min-width: 600px)" srcSet={wide} />
                        <source media="(min-width: 900px)" />
                        <source srcSet="/ok.webp" />
                        <img id="hero" src="/narrow.jpg" alt="Hero" />
                    </picture>
                );
            }
        "##;
    let mut sink = DiagnosticSink::new();
    let pb_bytes = compile_tsx_with_sink(tsx, Path::new("hero.tsx"), &mut sink).unwrap();
    let findings: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1085").collect();
    assert_eq!(findings.len(), 2, "{}", sink.to_text());
    assert!(findings[0].message.contains("`srcSet` is not a static string"), "{findings:?}");
    assert!(findings[1].message.contains("no `srcSet`"), "{findings:?}");
    let screen = UIScreen::parse(&pb_bytes).unwrap();
    let img = screen.root().children().get(0).unwrap();
    assert_eq!(img.image_sources().len(), 1);
    assert_eq!(img.image_sources().get(0).unwrap().srcset().to_str().unwrap(), "/ok.webp");
}

#[test]
fn media_and_embedded_elements_lower_to_their_node_types() {
    let tsx = r##"
            export default function MediaDemo() {
                return (
                    <Box id="container">
                        <img id="my-img" src="https://example.com/pic.jpg" alt="A photo" srcSet="https://example.com/pic-2x.jpg 2x" />
                        <video id="my-video" src="https://example.com/movie.mp4" poster="https://example.com/thumb.jpg" autoPlay loop muted controls playsInline />
                        <audio id="my-audio" src="https://example.com/song.mp3" controls loop />
                        <iframe id="my-iframe" src="https://example.com/embed" title="Embed Frame" />
                        <canvas id="my-canvas" width={300} height={200} />
                    </Box>
                );
            }
        "##;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 5);

    // 1. img -> Image
    let img = root.children().get(0).unwrap();
    assert_eq!(img.r#type(), layout_rust_proto::NodeType::Image);
    assert_eq!(img.semantic_tag(), SemanticTag::Img);
    assert_eq!(img.url().to_str().unwrap(), "https://example.com/pic.jpg");
    assert_eq!(img.image_alt().to_str().unwrap(), "A photo");
    assert_eq!(img.image_srcset().to_str().unwrap(), "https://example.com/pic-2x.jpg 2x");

    // 2. video -> Video
    let video = root.children().get(1).unwrap();
    assert_eq!(video.r#type(), layout_rust_proto::NodeType::Video);
    assert_eq!(video.semantic_tag(), SemanticTag::Video);
    assert_eq!(video.media_src().to_str().unwrap(), "https://example.com/movie.mp4");
    assert_eq!(video.media_poster().to_str().unwrap(), "https://example.com/thumb.jpg");
    assert!(video.media_auto_play());
    assert!(video.media_loop());
    assert!(video.media_muted());
    assert!(video.media_controls_visible());
    assert!(video.plays_inline());

    // 3. audio -> Audio
    let audio = root.children().get(2).unwrap();
    assert_eq!(audio.r#type(), layout_rust_proto::NodeType::Audio);
    assert!(audio.custom_type().is_empty());
    assert_eq!(audio.semantic_tag(), SemanticTag::Audio);
    assert_eq!(audio.url().to_str().unwrap(), "https://example.com/song.mp3");
    assert!(audio.media_controls_visible());
    assert!(audio.media_loop());

    // 4. iframe -> Html
    let iframe = root.children().get(3).unwrap();
    assert_eq!(iframe.r#type(), layout_rust_proto::NodeType::Html);
    assert_eq!(iframe.semantic_tag(), SemanticTag::Iframe);
    assert_eq!(iframe.url().to_str().unwrap(), "https://example.com/embed");

    // 5. canvas -> Canvas (NodeType::Canvas)
    let canvas = root.children().get(4).unwrap();
    assert_eq!(canvas.r#type(), layout_rust_proto::NodeType::Canvas);
    assert_eq!(canvas.semantic_tag(), SemanticTag::Canvas);
    assert!(canvas.has_canvas_2d());
}

#[test]
fn test_html_element_spellings() {
    let tsx = r##"
        export default function HtmlSpellings() {
            return (
                <Box id="container">
                    <Html id="h1">{"<p>one</p>"}</Html>
                    <HTML id="h2">{"<p>two</p>"}</HTML>
                    <html id="h3">{"<p>three</p>"}</html>
                    <iframe id="h4" srcDoc="<p>four</p>" />
                </Box>
            );
        }
    "##;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 4);
    for (idx, expected) in
        ["<p>one</p>", "<p>two</p>", "<p>three</p>", "<p>four</p>"].iter().enumerate()
    {
        let child = root.children().get(idx).unwrap();
        assert_eq!(child.r#type(), layout_rust_proto::NodeType::Html);
        assert_eq!(child.html_source().to_str().unwrap(), *expected);
    }
}

#[test]
fn test_canvas_and_animated_svg_lowering() {
    let tsx = r##"
        function drawWave(ctx, frame, state) {
            ctx.clearRect(0, 0, 300, 180);
            ctx.beginPath();
            ctx.arc(frame.pointer.x, frame.pointer.y, 10 + Math.sin(frame.t) * 4, 0, Math.TAU);
            ctx.fill();
        }

        export default function GraphicsScreen() {
            const [freq, setFreq] = useState(2);
            return (
                <VStack id="root">
                    <svg id="anim_svg" viewBox="0 0 300 180" animate targetFps={120}>
                        <circle cx={150 + Math.sin(t * freq) * 80} cy={90} r={16} fill="#3b82f6">
                            <animate attributeName="r" values="12;20;12" dur="2s" repeatCount="indefinite" calcMode="spline" keyTimes="0;0.5;1" keySplines="0.42 0 0.58 1;0.42 0 0.58 1" />
                        </circle>
                        <g>
                            <animateTransform attributeName="transform" type="rotate" from="0 150 90" to="360 150 90" dur="4s" repeatCount="indefinite" />
                            <rect x={130} y={70} width={40} height={40} strokeDashoffset={t * 10} fillOpacity={0.8} />
                        </g>
                    </svg>
                    <canvas
                        id="wave_canvas"
                        width={300}
                        height={180}
                        animate
                        targetFps={120}
                        watch={["freq"]}
                        draw={drawWave}
                    >
                        Interactive Sine Wave
                    </canvas>
                    <Canvas
                        id="inline_canvas"
                        width={200}
                        height={100}
                        draw={(ctx, frame, state) => {
                            ctx.fillRect(0, 0, 100, 50);
                        }}
                    />
                </VStack>
            );
        }
    "##;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 3);

    // 1. Animated <svg>
    let svg_node = root.children().get(0).unwrap();
    assert_eq!(svg_node.r#type(), layout_rust_proto::NodeType::Svg);
    let svg = svg_node.svg_element();
    assert!(svg.animate());
    assert_eq!(svg.target_fps(), 120);
    assert_eq!(svg.children().len(), 2);

    let circle = svg.children().get(0).unwrap();
    assert_eq!(circle.r#type(), layout_rust_proto::SvgElementType::Circle);
    assert_eq!(circle.children().len(), 1);
    let anim = circle.children().get(0).unwrap();
    assert_eq!(anim.r#type(), layout_rust_proto::SvgElementType::Animate);
    assert_eq!(anim.attribute_name().to_str().unwrap(), "r");
    assert_eq!(anim.repeat_count(), -1.0);
    assert_eq!(anim.dur_ms(), 2000);
    assert_eq!(anim.calc_mode(), layout_rust_proto::SvgCalcMode::Spline);
    assert_eq!(anim.values().len(), 3);
    assert_eq!(anim.key_times().len(), 3);
    assert_eq!(anim.key_splines().len(), 2);

    let group = svg.children().get(1).unwrap();
    let anim_tr = group.children().get(0).unwrap();
    assert_eq!(anim_tr.r#type(), layout_rust_proto::SvgElementType::AnimateTransform);
    assert_eq!(anim_tr.transform_type(), layout_rust_proto::SvgTransformType::Rotate);
    assert_eq!(anim_tr.values().len(), 2);
    assert_eq!(anim_tr.dur_ms(), 4000);

    // 2. Named helper <canvas>
    let canvas_node = root.children().get(1).unwrap();
    assert_eq!(canvas_node.r#type(), layout_rust_proto::NodeType::Canvas);
    let cfg = canvas_node.canvas_2d();
    assert_eq!(cfg.draw_fn().to_str().unwrap(), "drawWave");
    assert!(cfg.animate());
    assert_eq!(cfg.target_fps(), 120);
    assert_eq!(cfg.watch_keys().len(), 1);
    assert_eq!(cfg.watch_keys().get(0).unwrap().to_str().unwrap(), "freq");
    assert_eq!(canvas_node.text_value().to_str().unwrap(), "Interactive Sine Wave");

    // 3. Inline arrow <Canvas>
    let inline_canvas = root.children().get(2).unwrap();
    assert_eq!(inline_canvas.r#type(), layout_rust_proto::NodeType::Canvas);
    let inline_cfg = inline_canvas.canvas_2d();
    assert!(inline_cfg.draw_fn().to_str().unwrap().starts_with("__ae_canvas_draw_"));
    let script = &readable_js(screen.script_module().to_str().unwrap());
    assert!(script.contains("__ae_canvas_draw_"));
}

#[test]
fn test_list_filter_becomes_typed_filter_info() {
    // The predicate is written the way an author would write it, wrappers
    // and all, and has to reduce to the query key and the two fields.
    let tsx = r#"
            export default function Feed() {
                const [searchQuery, setSearchQuery] = useState('');
                return (
                    <Box id="root">
                        {(props.news_feed || [])
                            .filter(
                                (item) =>
                                    !searchQuery ||
                                    (item.title || '')
                                        .toLowerCase()
                                        .includes(searchQuery.toLowerCase()) ||
                                    (item.source || '')
                                        .toLowerCase()
                                        .includes(searchQuery.toLowerCase()),
                            )
                            .map((item) => (
                                <Text id="row">{item.title}</Text>
                            ))}
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let bytes = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("feed.tsx"),
        &mut sink,
        CompilerProfile::Strict,
    )
    .expect("A recognised filter must not fail a strict build");
    let screen = UIScreen::parse(&bytes).expect("Protobuf parse failed");
    let each = screen.root().children().get(0).unwrap();
    let rep = each.repeater();
    assert_eq!(rep.items_state_key().to_str().unwrap(), "news_feed");
    assert!(rep.has_filter(), "The filter must survive as a typed message");
    let filter = rep.filter();
    assert_eq!(filter.query_state_key().to_str().unwrap(), "searchQuery");
    let fields: Vec<&str> = filter.match_fields().iter().map(|f| f.to_str().unwrap()).collect();
    assert_eq!(fields, vec!["title", "source"]);
    assert_eq!(sink.error_count(), 0);
    assert_eq!(sink.warning_count(), 0);

    // A list with no filter must not gain an empty one, or every reader
    // would have to tell "filters on nothing" apart from "does not filter".
    let plain = r#"
            export default function Plain() {
                return (
                    <Box id="root">
                        {(props.news_feed || []).map((item) => (
                            <Text id="row">{item.title}</Text>
                        ))}
                    </Box>
                );
            }
        "#;
    let mut plain_sink = aether_web_ssr::DiagnosticSink::new();
    let plain_bytes = compile_tsx_with_sink(plain, Path::new("plain.tsx"), &mut plain_sink)
        .expect("Compilation failed");
    let plain_screen = UIScreen::parse(&plain_bytes).expect("Protobuf parse failed");
    assert!(!plain_screen.root().children().get(0).unwrap().repeater().has_filter());
}

#[test]
fn test_unsupported_list_filter_is_reported_not_dropped() {
    // An imperative `.filter(...)` callback cannot be lowered to a CEL
    // expression or `FilterInfo`, and must be reported with AE1044 rather than
    // discarded in silence.
    let tsx = r#"
            export default function Feed() {
                return (
                    <Box id="root">
                        {(props.news_feed || [])
                            .filter((item) => {
                                console.log(item.score);
                                return item.score > 10;
                            })
                            .map((item) => (
                                <Text id="row">{item.title}</Text>
                            ))}
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let bytes = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("feed.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    )
    .expect("Permissive must still produce bytes");
    let screen = UIScreen::parse(&bytes).expect("Protobuf parse failed");
    assert!(!screen.root().children().get(0).unwrap().repeater().has_filter());
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1044"));
    assert_eq!(sink.error_count(), 1);

    // Permissive still produces bytes; parity does not.
    let mut parity_sink = aether_web_ssr::DiagnosticSink::new();
    assert!(compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("feed.tsx"),
        &mut parity_sink,
        CompilerProfile::Parity,
    )
    .is_err());
}

#[test]
fn test_list_filter_predicate_and_conditional_collection_become_conditional_render() {
    let tsx = r#"
            export default function TodoFeed() {
                const [todos] = useState([
                    { id: 1, title: 'A', completed: false, score: 20 },
                    { id: 2, title: 'B', completed: true, score: 5 },
                ]);
                const [filter] = useState('all');
                const activeTodos = todos.filter((t) => !t.completed);
                const completedTodos = todos.filter((t) => t.completed);
                const filteredTodos =
                    filter === 'active'
                        ? activeTodos
                        : filter === 'completed'
                            ? completedTodos
                            : todos;
                return (
                    <VStack id="root">
                        {todos
                            .filter((row) => row.score > 10)
                            .map((item) => (
                                <Text id="scored" key={item.id}>{item.title}</Text>
                            ))}
                        {filteredTodos.map((item) => (
                            <Box id="todo_row" key={item.id}>
                                <Text id="todo_title">{item.title}</Text>
                            </Box>
                        ))}
                    </VStack>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let bytes = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("todo_feed.tsx"),
        &mut sink,
        CompilerProfile::Strict,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&bytes).expect("Protobuf parse failed");
    let root = screen.root();

    // 1. Direct boolean predicate `.filter((row) => row.score > 10)`
    let scored_each = root.children().get(0).unwrap();
    assert_eq!(scored_each.repeater().items_state_key().to_str().unwrap(), "todos");
    assert!(!scored_each.repeater().has_filter());
    let scored_row = scored_each.children().get(0).unwrap();
    assert_eq!(render_conditions(&scored_row), vec![Some(("_>_".to_string(), 2))]);
    let scored_atoms = binding_atoms(&scored_row, SPEC_CONDITIONAL_RENDER);
    assert!(scored_atoms.iter().any(|a| a == "id:item.score"), "{scored_atoms:?}");

    // 2. Conditional collection `filter === 'active' ? activeTodos : filter === 'completed' ?
    //    completedTodos : todos`
    let todo_each = root.children().get(1).unwrap();
    assert_eq!(todo_each.repeater().items_state_key().to_str().unwrap(), "todos");
    assert!(!todo_each.repeater().has_filter());
    let todo_row = todo_each.children().get(0).unwrap();
    assert_eq!(render_conditions(&todo_row), vec![Some(("_?_:_".to_string(), 3))]);
    let todo_atoms = binding_atoms(&todo_row, SPEC_CONDITIONAL_RENDER);
    assert!(todo_atoms.iter().any(|a| a == "id:filter"), "{todo_atoms:?}");
    assert!(todo_atoms.iter().any(|a| a == "id:item.completed"), "{todo_atoms:?}");
}

#[test]
fn test_list_filter_edge_cases_and_mismatched_roots() {
    let tsx = r#"
            export default function EdgeCaseFeed() {
                const [todos] = useState([
                    { id: 1, title: 'Alpha', completed: false, score: 20, item: true },
                ]);
                const [showActive] = useState(true);
                const [query] = useState('al');
                const activeTodos = todos.filter((t) => !t.completed);
                const isHigh = (t: { score: number }) => t.score > 10;
                return (
                    <VStack id="root">
                        {(showActive ? activeTodos : todos)
                            .filter((t) => t.title.toLowerCase().includes(query.toLowerCase()))
                            .map((item) => (
                                <Text id="chained_cond_query" key={item.id}>{item.title}</Text>
                            ))}
                        {(showActive ? activeTodos : []).map((item) => (
                            <Text id="empty_alt" key={item.id}>{item.title}</Text>
                        ))}
                        {todos.filter(isHigh).map((item) => (
                            <Text id="named_pred" key={item.id}>{item.title}</Text>
                        ))}
                        {todos
                            .filter((idx, item) => idx.score > item)
                            .map((item, idx) => (
                                <Text id="swapped_params" key={item.id}>{item.title}</Text>
                            ))}
                        {todos
                            .filter(({ item }) => item)
                            .map((item) => (
                                <Text id="destructured_same_name" key={item.id}>{item.title}</Text>
                            ))}
                    </VStack>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let bytes = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("edge_feed.tsx"),
        &mut sink,
        CompilerProfile::Strict,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&bytes).expect("Protobuf parse failed");
    let root = screen.root();

    // 1. Conditional base + outer `.filter(includes(query))` must preserve BOTH filters via CEL
    //    `_&&_`
    let chained_each = root.children().get(0).unwrap();
    assert!(!chained_each.repeater().has_filter());
    let chained_row = chained_each.children().get(0).unwrap();
    assert_eq!(render_conditions(&chained_row), vec![Some(("_&&_".to_string(), 2))]);
    let chained_atoms = binding_atoms(&chained_row, SPEC_CONDITIONAL_RENDER);
    assert!(chained_atoms.iter().any(|a| a == "id:showActive"), "{chained_atoms:?}");
    assert!(chained_atoms.iter().any(|a| a == "id:item.completed"), "{chained_atoms:?}");
    assert!(chained_atoms.iter().any(|a| a == "id:query"), "{chained_atoms:?}");

    // 2. Empty array `[]` alternate lowers to `false` (not `true`)
    let empty_alt_each = root.children().get(1).unwrap();
    let empty_alt_row = empty_alt_each.children().get(0).unwrap();
    let empty_alt_ast = binding_ast(&empty_alt_row, SPEC_CONDITIONAL_RENDER);
    let empty_alt_arg2 = empty_alt_ast.call_expr().args().get(2).unwrap();
    assert!(empty_alt_arg2.const_expr().has_bool_value());
    assert!(!empty_alt_arg2.const_expr().bool_value());

    // 3. Named predicate function `todos.filter(isHigh)`
    let named_each = root.children().get(2).unwrap();
    let named_row = named_each.children().get(0).unwrap();
    let named_atoms = binding_atoms(&named_row, SPEC_CONDITIONAL_RENDER);
    assert!(named_atoms.iter().any(|a| a == "id:item"), "{named_atoms:?}");
    assert!(named_atoms.iter().any(|a| a == "str:score"), "{named_atoms:?}");

    // 4. Swapped 2-parameter `(idx, item) => idx.score > item` with `.map((item, idx) => ...)`
    let swapped_each = root.children().get(3).unwrap();
    let swapped_row = swapped_each.children().get(0).unwrap();
    let swapped_atoms = binding_atoms(&swapped_row, SPEC_CONDITIONAL_RENDER);
    assert!(swapped_atoms.iter().any(|a| a == "id:item.score"), "{swapped_atoms:?}");
    assert!(swapped_atoms.iter().any(|a| a == "id:idx"), "{swapped_atoms:?}");

    // 5. Destructured `{ item }` parameter with `.map((item) => ...)`
    let destruct_each = root.children().get(4).unwrap();
    let destruct_row = destruct_each.children().get(0).unwrap();
    let destruct_atoms = binding_atoms(&destruct_row, SPEC_CONDITIONAL_RENDER);
    assert!(destruct_atoms.iter().any(|a| a == "id:item.item"), "{destruct_atoms:?}");

    // 6. Mismatched conditional roots must emit AE1044
    let bad_tsx = r#"
            export default function BadConditionalRoots() {
                const [todos] = useState([{ id: 1, title: 'A', completed: false }]);
                const [archived] = useState([{ id: 2, title: 'B', completed: true }]);
                const [showActive] = useState(true);
                const list = showActive ? todos.filter((t) => !t.completed) : archived;
                return (
                    <VStack>
                        {list.map((item) => (
                            <Text key={item.id}>{item.title}</Text>
                        ))}
                    </VStack>
                );
            }
        "#;
    let mut bad_sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink_and_profile(
        bad_tsx,
        Path::new("bad_roots.tsx"),
        &mut bad_sink,
        CompilerProfile::Permissive,
    );
    assert!(
        bad_sink
            .diagnostics()
            .iter()
            .any(|d| d.code == DiagnosticCode::ListFilterNotCarried.as_str()),
        "Expected AE1044 for mismatched conditional roots, got: {:?}",
        bad_sink.diagnostics()
    );
}

#[test]
fn test_jsx_variable_inlining() {
    let tsx = r#"
            export default function App() {
                const headerContent = (
                    <HStack>
                        <Text>Studio Header</Text>
                    </HStack>
                );

                const footerContent = <Box><Text>Footer</Text></Box>;

                return (
                    <VStack>
                        {headerContent}
                        <Box><Text>Body</Text></Box>
                        {footerContent}
                    </VStack>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.r#type(), NodeType::Stack);
    assert_eq!(root.children().len(), 3);

    let header = root.children().get(0).unwrap();
    assert_eq!(header.r#type(), NodeType::Stack);
    assert_eq!(header.children().len(), 1);
    let header_text = header.children().get(0).unwrap();
    assert_eq!(header_text.text_value().to_str().unwrap(), "Studio Header");

    let body = root.children().get(1).unwrap();
    assert_eq!(body.r#type(), NodeType::Box);

    let footer = root.children().get(2).unwrap();
    assert_eq!(footer.r#type(), NodeType::Box);
    assert_eq!(footer.children().len(), 1);
    let footer_text = footer.children().get(0).unwrap();
    assert_eq!(footer_text.text_value().to_str().unwrap(), "Footer");
}

#[test]
fn test_jsx_variable_return_direct() {
    let tsx = r#"
            export default function App() {
                const mainLayout = (
                    <VStack>
                        <Text>Main Layout</Text>
                    </VStack>
                );
                return mainLayout;
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.r#type(), NodeType::Stack);
    assert_eq!(root.children().len(), 1);
    let text = root.children().get(0).unwrap();
    assert_eq!(text.text_value().to_str().unwrap(), "Main Layout");
}

#[test]
fn test_jsx_fragment_variable_inlining() {
    let tsx = r#"
            export default function App() {
                const navItems = (
                    <>
                        <Text>Item 1</Text>
                        <Text>Item 2</Text>
                    </>
                );
                return (
                    <VStack>
                        {navItems}
                    </VStack>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.r#type(), NodeType::Stack);
    // A fragment adds no node: its children are the stack's own items.
    assert_eq!(root.children().len(), 2);
    assert_eq!(root.children().get(0).unwrap().text_value().to_str().unwrap(), "Item 1");
    assert_eq!(root.children().get(1).unwrap().text_value().to_str().unwrap(), "Item 2");
}

#[test]
fn test_fragments_add_no_node_wherever_they_are_written() {
    // `<>`, `<Fragment>` and `<React.Fragment key>` splice their children
    // into the parent: a stack, a repeater row template, the screen root, a
    // component's return; an `<option>` in a fragment still folds into its
    // picker.
    let tsx = r#"
            import React, { Fragment } from "react";
            function Pair({ a }) {
                return <><Text id="p1">{a}</Text><Text id="p2">{a}</Text></>;
            }
            export default function App() {
                const [items] = useState([{ id: "x" }]);
                const [v, setV] = useState("a");
                return (
                    <HStack id="root">
                        <Fragment><Text id="f1">f1</Text><Text id="f2">f2</Text></Fragment>
                        <Pair a="q" />
                        {items.map((it) => (
                            <React.Fragment key={it.id}>
                                <Text>head</Text>
                                <Text>body</Text>
                            </React.Fragment>
                        ))}
                        <select id="pick" value={v} onChange={(e) => setV(e.target.value)}>
                            <><option value="a">A</option><option value="b">B</option></>
                        </select>
                    </HStack>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let ids: Vec<String> =
        root.children().iter().map(|c| c.id().to_str().unwrap().to_owned()).collect();
    assert_eq!(&ids[..4], ["f1", "f2", "p1", "p2"], "{ids:?}");
    let each = root.children().get(4).unwrap();
    assert_eq!(each.r#type(), NodeType::Each, "{root:?}");
    assert_eq!(each.children().len(), 2, "{each:?}");
    assert!(each.children().iter().all(|c| c.r#type() == NodeType::Text), "{each:?}");
    let picker = root.children().get(5).unwrap();
    assert_eq!(picker.children().len(), 0, "{picker:?}");
    assert_eq!(picker.select_options().len(), 2, "{picker:?}");
}

#[test]
fn test_jsx_variable_conditional_logical_and() {
    let tsx = r#"
            export default function App() {
                const [showBanner, setShowBanner] = useState(true);
                const banner = (
                    <Box>
                        <Text>Special Offer</Text>
                    </Box>
                );
                return (
                    <VStack>
                        {showBanner && banner}
                    </VStack>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.r#type(), NodeType::Stack);
    assert_eq!(root.children().len(), 1);
    let banner_node = root.children().get(0).unwrap();
    assert_eq!(banner_node.r#type(), NodeType::Box);
    assert_eq!(banner_node.children().len(), 1);
    assert_eq!(
        banner_node.children().get(0).unwrap().text_value().to_str().unwrap(),
        "Special Offer"
    );
    let has_cond = banner_node
        .state_bindings()
        .iter()
        .any(|b| aether_style_kv::effective_binding_key(b) == SPEC_CONDITIONAL_RENDER);
    assert!(has_cond);
}

/// The render conditions on `node`, as `(function, arity)` of the CEL
/// call, or `None` for a bare identifier -- enough to tell `x` from `!x`
/// from `a && b` without depending on how state keys are spelled.
fn render_conditions(node: &layout_rust_proto::UINodeView<'_>) -> Vec<Option<(String, usize)>> {
    node.state_bindings()
        .iter()
        .filter(|b| aether_style_kv::effective_binding_key(*b) == SPEC_CONDITIONAL_RENDER)
        .map(|b| {
            let ast = b.ast();
            ast.has_call_expr().then(|| {
                let call = ast.call_expr();
                (call.function().to_str().unwrap().to_string(), call.args().len())
            })
        })
        .collect()
}

#[test]
fn test_dynamic_ternary_child_keeps_both_branches() {
    let tsx = r#"
            export default function App() {
                const [open, setOpen] = useState(false);
                return (
                    <VStack>
                        {open ? <Text>Shown</Text> : <Text>Hidden</Text>}
                    </VStack>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 2, "both branches must survive: {root:?}");

    let shown = root.children().get(0).unwrap();
    let hidden = root.children().get(1).unwrap();
    assert_eq!(shown.text_value().to_str().unwrap(), "Shown");
    assert_eq!(hidden.text_value().to_str().unwrap(), "Hidden");

    let shown_conds = render_conditions(&shown);
    assert_eq!(shown_conds.len(), 1, "one render condition on the consequent");
    let hidden_conds = render_conditions(&hidden);
    assert_eq!(
        hidden_conds,
        vec![Some(("!_".to_string(), 1))],
        "the alternate is guarded by the negated test"
    );

    // The negation wraps exactly the consequent's condition.
    let shown_ast = format!("{:?}", shown.state_bindings().get(0).unwrap().ast());
    let negated = hidden.state_bindings().get(0).unwrap().ast();
    let operand = format!("{:?}", negated.call_expr().args().get(0).unwrap());
    assert_eq!(operand, shown_ast);
}

#[test]
fn test_ternary_with_a_null_branch_guards_the_other() {
    let tsx = r#"
            export default function App() {
                const [open, setOpen] = useState(false);
                return (
                    <VStack>
                        {open ? <Text>Shown</Text> : null}
                        {open ? null : <Text>Hidden</Text>}
                    </VStack>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 2);
    let shown = root.children().get(0).unwrap();
    let hidden = root.children().get(1).unwrap();
    assert_eq!(shown.text_value().to_str().unwrap(), "Shown");
    assert_eq!(render_conditions(&shown).len(), 1);
    assert_ne!(render_conditions(&shown)[0], Some(("!_".to_string(), 1)));
    assert_eq!(hidden.text_value().to_str().unwrap(), "Hidden");
    assert_eq!(render_conditions(&hidden), vec![Some(("!_".to_string(), 1))]);
}

#[test]
fn test_nested_render_conditions_fold_into_one_binding() {
    let tsx = r#"
            export default function App() {
                const [a, setA] = useState(false);
                const [b, setB] = useState(false);
                return (
                    <VStack>
                        {a ? (b && <Text>Both</Text>) : <Text>Not a</Text>}
                    </VStack>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 2);
    let both = root.children().get(0).unwrap();
    assert_eq!(both.text_value().to_str().unwrap(), "Both");
    // One binding, `a && b`, not two `conditional_render` entries: the
    // renderers only honour the first one on a node.
    assert_eq!(render_conditions(&both), vec![Some(("_&&_".to_string(), 2))]);
    let not_a = root.children().get(1).unwrap();
    assert_eq!(render_conditions(&not_a), vec![Some(("!_".to_string(), 1))]);
}

#[test]
fn test_static_ternary_still_picks_a_branch_at_compile_time() {
    let tsx = r#"
            export default function App() {
                const show = true;
                const label = "";
                return (
                    <VStack>
                        {show ? <Text>A</Text> : <Text>B</Text>}
                        {label ? <Text>C</Text> : <Text>D</Text>}
                    </VStack>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 2);
    let a = root.children().get(0).unwrap();
    let d = root.children().get(1).unwrap();
    assert_eq!(a.text_value().to_str().unwrap(), "A");
    assert_eq!(d.text_value().to_str().unwrap(), "D");
    assert!(render_conditions(&a).is_empty(), "a compile-time choice needs no runtime guard");
    assert!(render_conditions(&d).is_empty());
}

#[test]
fn test_component_and_repeater_bodies_may_render_two_nodes() {
    let tsx = r#"
            function Badge({ on }) {
                return on ? <Text>On</Text> : <Text>Off</Text>;
            }
            export default function App() {
                const [on, setOn] = useState(true);
                const [items] = useState([{ done: true }, { done: false }]);
                return (
                    <VStack>
                        <Badge on={on} />
                        {items.map(item => item.done ? <Text>done</Text> : <Text>todo</Text>)}
                    </VStack>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(
        root.children().len(),
        3,
        "Badge renders two guarded nodes into its parent, plus the list: {root:?}"
    );
    let on = root.children().get(0).unwrap();
    let off = root.children().get(1).unwrap();
    assert_eq!(on.text_value().to_str().unwrap(), "On");
    assert_eq!(off.text_value().to_str().unwrap(), "Off");
    assert_eq!(render_conditions(&on).len(), 1);
    assert_eq!(render_conditions(&off), vec![Some(("!_".to_string(), 1))]);
    // Each node the component call rendered is a component subtree with its own content LFH.
    assert_eq!(on.lfh().to_str().unwrap(), aether_lfh::subtree_lfh(on));
    assert_eq!(off.lfh().to_str().unwrap(), aether_lfh::subtree_lfh(off));
    assert_ne!(on.lfh(), off.lfh(), "different subtrees, different LFHs");

    let list = root.children().get(2).unwrap();
    assert_eq!(list.r#type(), NodeType::Each);
    assert_eq!(list.children().len(), 2, "the repeater template keeps both rows");
    assert_eq!(
        render_conditions(&list.children().get(1).unwrap()),
        vec![Some(("!_".to_string(), 1))]
    );
}

#[test]
fn test_screen_root_ternary_is_boxed() {
    let tsx = r#"
            export default function App() {
                const [ready, setReady] = useState(false);
                return ready ? <Text>Ready</Text> : <Text>Loading</Text>;
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.r#type(), NodeType::Box, "a screen needs one root node");
    assert_eq!(root.children().len(), 2);
    assert_eq!(root.children().get(0).unwrap().text_value().to_str().unwrap(), "Ready");
    assert_eq!(
        render_conditions(&root.children().get(1).unwrap()),
        vec![Some(("!_".to_string(), 1))]
    );
}

/// The ids of `node` and everything under it, in document order.
fn ids_in_document_order(node: &layout_rust_proto::UINodeView<'_>, out: &mut Vec<String>) {
    out.push(node.id().to_str().unwrap().to_string());
    for child in node.children().iter() {
        ids_in_document_order(&child, out);
    }
}

#[test]
fn node_ids_follow_the_order_nodes_join_the_tree() {
    // 5.6: a node takes its id as it is emitted under its parent, before
    // its children -- the numbering the bottom-up build produced by
    // assigning ids before recursing.
    let tsx = r#"
            export default function App() {
                return (
                    <VStack>
                        <Text>a</Text>
                        <Box><Text>b</Text></Box>
                        <Text>c</Text>
                    </VStack>
                );
            }
        "#;
    let expected = |seq: usize| -> String {
        let mut buf = [0u8; 8];
        aether_common::base62::node_id_seq(b"/index", seq, &mut buf).to_string()
    };
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let mut ids = Vec::new();
    ids_in_document_order(&screen.root(), &mut ids);
    assert_eq!(ids, [expected(1), expected(2), expected(3), expected(4), expected(5)]);

    // The screen's wrapper box is the exception: it exists only once the
    // body has rendered a second node, and is numbered after both.
    let tsx = r#"
            export default function App() {
                const [ready, setReady] = useState(false);
                return ready ? <Text>Ready</Text> : <Text>Loading</Text>;
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let mut ids = Vec::new();
    ids_in_document_order(&screen.root(), &mut ids);
    assert_eq!(ids, [expected(3), expected(1), expected(2)]);
}

#[test]
fn a_screen_that_renders_nothing_has_an_empty_box_root() {
    let tsx = r#"
            export default function App() {
                return null;
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let mut buf = [0u8; 8];
    assert_eq!(root.r#type(), NodeType::Box, "{root:?}");
    assert_eq!(
        root.id().to_str().unwrap(),
        aether_common::base62::node_id_seq(b"/index", 1, &mut buf)
    );
    assert_eq!(root.children().len(), 0);
}

#[test]
fn a_component_inlined_at_the_screen_root_stamps_its_lfh_on_what_it_rendered() {
    let expected = |seq: usize| -> String {
        let mut buf = [0u8; 8];
        aether_common::base62::node_id_seq(b"/index", seq, &mut buf).to_string()
    };
    // One node: it is the root itself, no wrapper.
    let tsx = r#"
            function Card() {
                return <Box><Text>hi</Text></Box>;
            }
            export default function App() {
                return <Card />;
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.id().to_str().unwrap(), expected(1));
    assert_eq!(root.children().len(), 1, "{root:?}");
    assert!(!root.lfh().is_empty(), "the component's LFH goes on the root it rendered: {root:?}");
    assert!(root.children().get(0).unwrap().lfh().is_empty());

    // Two nodes: the wrapper box is not the component's, its children are.
    let tsx = r#"
            function Badge({ on }) {
                return on ? <Text>On</Text> : <Text>Off</Text>;
            }
            export default function App() {
                const [on, setOn] = useState(true);
                return <Badge on={on} />;
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.r#type(), NodeType::Box);
    assert_eq!(root.id().to_str().unwrap(), expected(3));
    assert!(root.lfh().is_empty(), "{root:?}");
    assert_eq!(root.children().len(), 2);
    let on = root.children().get(0).unwrap();
    let off = root.children().get(1).unwrap();
    assert_eq!(on.lfh().to_str().unwrap(), aether_lfh::subtree_lfh(on));
    assert_eq!(off.lfh().to_str().unwrap(), aether_lfh::subtree_lfh(off));
    assert_eq!(render_conditions(&off), vec![Some(("!_".to_string(), 1))]);
}

#[test]
fn a_ternary_branch_that_renders_two_nodes_guards_each_of_them() {
    let tsx = r#"
            export default function App() {
                const [a, setA] = useState(false);
                const [b, setB] = useState(false);
                return (
                    <VStack>
                        {a ? (b ? <Text>X</Text> : <Text>Y</Text>) : <Text>Z</Text>}
                    </VStack>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 3, "{root:?}");
    let texts: Vec<String> =
        root.children().iter().map(|n| n.text_value().to_str().unwrap().to_string()).collect();
    assert_eq!(texts, ["X", "Y", "Z"]);
    // The outer test is conjoined onto both nodes of the consequent -- the
    // first as a copy, the last as the condition itself -- and negated
    // onto the alternate.
    for i in 0..2 {
        let node = root.children().get(i).unwrap();
        assert_eq!(render_conditions(&node), vec![Some(("_&&_".to_string(), 2))], "{node:?}");
    }
    assert_eq!(
        render_conditions(&root.children().get(2).unwrap()),
        vec![Some(("!_".to_string(), 1))]
    );
}

#[test]
fn options_rendered_under_a_condition_still_fold_into_the_picker() {
    // An `<option>` is never a child: whether it came straight from the
    // markup, from an `<optgroup>`, or from an `&&` or ternary, it folds
    // into `select_options`, in document order.
    let tsx = r#"
            export default function App() {
                const [more, setMore] = useState(false);
                return (
                    <select>
                        <option value="a">A</option>
                        {more && <option value="b">B</option>}
                        <optgroup label="G"><option value="c">C</option></optgroup>
                        {more ? <option value="d">D</option> : <option value="e">E</option>}
                    </select>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 0, "{root:?}");
    let options: Vec<(String, String)> = root
        .select_options()
        .iter()
        .map(|o| {
            (o.value().to_str().unwrap().to_string(), o.group_label().to_str().unwrap().to_string())
        })
        .collect();
    let expected = [("a", ""), ("b", ""), ("c", "G"), ("d", ""), ("e", "")];
    assert_eq!(options, expected.map(|(v, g)| (v.to_string(), g.to_string())));
}

#[test]
fn test_boolean_and_null_literals_render_nothing() {
    let tsx = r#"
            export default function App() {
                return (
                    <VStack>
                        {true}
                        {false}
                        {null}
                        <Text>only</Text>
                    </VStack>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 1, "{root:?}");
    assert_eq!(root.children().get(0).unwrap().text_value().to_str().unwrap(), "only");
}

#[test]
fn test_quoted_svg_attributes_stay_strings() {
    let tsx = r#"
            export default function App() {
                const [r, setR] = useState(4);
                return (
                    <svg viewBox="0 0 10 10">
                        <circle cx="007" cy={5} r={r * 2} fill="0" />
                    </svg>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb =
        compile_tsx_with_sink(tsx, Path::new("svg.tsx"), &mut sink).expect("Compilation failed");
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1058"), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.r#type(), NodeType::Svg);
    let svg = root.svg_element();
    let circle = svg.children().get(0).unwrap();
    let atoms = |e: &expr_rust_proto::ExprView<'_>| {
        let mut out = Vec::new();
        cel_atoms(e, &mut out);
        out
    };
    // `"007"` was retyped to the integer 7 (and `fill="0"` to 0).
    assert_eq!(atoms(&circle.cx()), vec!["str:007".to_string()]);
    assert_eq!(atoms(&circle.fill()), vec!["str:0".to_string()]);
    assert_eq!(atoms(&circle.cy()), vec!["int:5".to_string()]);
    assert_eq!(atoms(&circle.r())[0], "fn:_*_");
}

#[test]
fn a_numeric_literal_reads_as_its_display_text_whether_borrowed_or_printed() {
    // `number_text` borrows the source when the literal is spelled the way
    // `f64::Display` prints it and prints the value otherwise; either way
    // the text must be byte-for-byte what `to_string()` gave before (5.7).
    let borrowed = [
        "0",
        "1",
        "12",
        "100",
        "0.5",
        "12.75",
        "0.1",
        "3.14159",
        "0.000001",
        "4.35",
        "2.675",
        "123456789012345",
    ];
    let printed = [
        "1.0",
        "1.50",
        "10.10",
        "0.0",
        "1e3",
        "1E3",
        "1e21",
        "1e-7",
        "0.1e1",
        ".5",
        "5.",
        "0x10",
        "0b101",
        "0o17",
        "1_000",
        "1234567890123456",
        "1000000000000000",
        "0.30000000000000004",
        "9007199254740993",
        "123456789012345678",
    ];
    let allocator = Allocator::default();
    for (literal, expect_borrowed) in
        borrowed.iter().map(|l| (*l, true)).chain(printed.iter().map(|l| (*l, false)))
    {
        let source: &str = allocator.alloc_str(&format!("x = {literal};"));
        let program = Parser::new(&allocator, source, SourceType::default()).parse().program;
        let Some(Statement::ExpressionStatement(statement)) = program.body.first() else {
            panic!("{literal}: not an expression statement")
        };
        let Expression::AssignmentExpression(assignment) = &statement.expression else {
            panic!("{literal}: not an assignment")
        };
        let Expression::NumericLiteral(n) = &assignment.right else {
            panic!("{literal}: not a numeric literal")
        };
        let text = number_text(n);
        assert_eq!(text, n.value.to_string(), "{literal}");
        assert_eq!(
            matches!(text, Cow::Borrowed(_)),
            expect_borrowed,
            "{literal}: borrowed only when spelled as it prints"
        );
    }
}

#[test]
fn label_node_type_distinguishes_text_labels_from_control_wrappers() {
    let tsx = r#"
        export default function LabelDemo() {
            return (
                <Box>
                    <label htmlFor="email">Email</label>
                    <label htmlFor="name">Name <span>*</span></label>
                    <label>
                        <input type="checkbox" />
                        <span>Remember me</span>
                    </label>
                    <label>
                        <select>
                            <option value="a">A</option>
                        </select>
                    </label>
                </Box>
            );
        }
    "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 4);

    // 1. Plain text <label htmlFor="email">Email</label> -> NodeType::Text
    let plain_label = root.children().get(0).unwrap();
    assert_eq!(plain_label.r#type(), layout_rust_proto::NodeType::Text);
    assert_eq!(plain_label.semantic_tag(), SemanticTag::Label);

    // 2. Inline-phrasing <label htmlFor="name">Name <span>*</span></label> -> NodeType::Text
    let inline_span_label = root.children().get(1).unwrap();
    assert_eq!(inline_span_label.r#type(), layout_rust_proto::NodeType::Text);
    assert_eq!(inline_span_label.semantic_tag(), SemanticTag::Label);

    // 3. Implicit control wrapper <label><input /><span>...</span></label> -> NodeType::Box
    let checkbox_label = root.children().get(2).unwrap();
    assert_eq!(checkbox_label.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(checkbox_label.semantic_tag(), SemanticTag::Label);
    assert_eq!(checkbox_label.children().len(), 2);

    // 4. Implicit select wrapper <label><select>...</select></label> -> NodeType::Box
    let select_label = root.children().get(3).unwrap();
    assert_eq!(select_label.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(select_label.semantic_tag(), SemanticTag::Label);
    assert_eq!(select_label.children().len(), 1);
}

#[test]
fn test_a_map_callbacks_constants_are_bound_and_its_other_statements_reported() {
    // #13: the first `return` of a render callback used to be taken and
    // the statements before it dropped, so `label` rendered as a read of a
    // state key nobody wrote. The callback's `const`s are bound for its
    // markup now, as a component body's are; any other statement before
    // the `return` is skipped and is AE1076.
    let tsx = r#"
            export default function App() {
                const [items] = useState([{ id: "a", name: "Ada", hidden: false }]);
                return (
                    <Box id="root">
                        {items.map((item) => {
                            const label = item.name.toUpperCase();
                            return <Text key={item.id}>{label}</Text>;
                        })}
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("list.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().iter().all(|d| d.code != "AE1076"), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let text = format!("{:?}", screen.root().children().get(0).unwrap().children().get(0).unwrap());
    assert!(text.contains("toUpperCase"), "{text}");
    assert!(!text.contains("\"label\""), "{text}");

    let early_return = r#"
            export default function App() {
                const [items] = useState([{ id: "a", name: "Ada", hidden: false }]);
                return (
                    <Box id="root">
                        {items.map((item) => {
                            if (item.hidden) return null;
                            const label = item.name.toUpperCase();
                            return <Text key={item.id}>{label}</Text>;
                        })}
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink(early_return, Path::new("list.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().iter().all(|d| d.code != "AE1076"), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let each = screen.root().children().get(0).unwrap();
    assert!(!format!("{:?}", each.repeater().key()).is_empty());
    let row = each.children().get(0).unwrap();
    let row_debug = format!("{row:?}");
    assert!(is_guarded(&row), "{row_debug}");
    assert!(row_debug.contains("toUpperCase"), "{row_debug}");

    let non_returning = r#"
            export default function App() {
                const [items] = useState([{ id: "a", name: "Ada", hidden: false }]);
                return (
                    <Box id="root">
                        {items.map((item) => {
                            if (item.hidden) { console.log(item.id); }
                            return <Text key={item.id}>{item.name}</Text>;
                        })}
                        {items.map((item) => { return <Text key={item.id}>{item.name}</Text>; })}
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    assert!(compile_tsx_with_sink_and_profile(
        non_returning,
        Path::new("list.tsx"),
        &mut sink,
        CompilerProfile::Parity
    )
    .is_err());
    let found: Vec<&AetherDiagnostic> =
        sink.diagnostics().iter().filter(|d| d.code == "AE1076").collect();
    assert_eq!(found.len(), 1, "{:#?}", sink.diagnostics());
    assert_eq!(found[0].severity, DiagnosticSeverity::Error);
    assert!(found[0].span.snippet.contains("if (item.hidden)"), "{:?}", found[0].span);
}

#[test]
fn test_a_map_callbacks_parameters_shadow_same_named_outer_bindings() {
    // Round 3 #12: names were resolved from the component's scope and never
    // saw the callback's parameters, so `index` below read the state
    // `index` and `item` the prop `item`. A parameter of the callback is
    // the runtime's per-row value, as in JavaScript: the binding reads the
    // repeater's own identifier, exactly as with no outer binding at all.
    fn row_binding(tsx: &str) -> String {
        let mut sink = DiagnosticSink::new();
        let pb = compile_tsx_with_sink(tsx, Path::new("list.tsx"), &mut sink)
            .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
        let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
        let each = screen.root().children().get(screen.root().children().len() - 1).unwrap();
        format!("{:?}", each.children().get(0).unwrap())
    }
    let plain = row_binding(
        r#"export default function App() {
            const [items] = useState([{ name: "a" }]);
            return <Box id="root">{items.map((item, index) => <Text id="t">{index}{item.name}</Text>)}</Box>;
        }"#,
    );
    let shadowing_state = row_binding(
        r#"export default function App() {
            const [items] = useState([{ name: "a" }]);
            const [index, setIndex] = useState(7);
            return <Box id="root">{items.map((item, index) => <Text id="t">{index}{item.name}</Text>)}</Box>;
        }"#,
    );
    assert_eq!(shadowing_state, plain);
    let shadowing_prop = row_binding(
        r#"function List({ item, items }) {
            return <VStack>{items.map((item, index) => <Text id="t">{index}{item.name}</Text>)}</VStack>;
        }
        export default function App() {
            const [items] = useState([{ name: "a" }]);
            return <Box id="root"><List item={{ name: "outer" }} items={items} /></Box>;
        }"#,
    );
    assert!(!shadowing_prop.contains("outer"), "{shadowing_prop}");
}

#[test]
fn test_a_callback_parameter_shadows_a_component_of_its_name() {
    // `({ icon: Icon }) => <Icon />` renders the row's own `icon`, as in
    // React; the top-level `Icon` used to be inlined in its place with
    // nothing said. The compiler cannot inline a value, so it says so.
    let tsx = r#"
            function Icon() { return <Text id="wrong">top-level Icon</Text>; }
            export default function App() {
                const [features] = useState([{ title: "a" }]);
                return (
                    <VStack id="root">
                        {features.map(({ icon: Icon, title }) => <Icon key={title} />)}
                    </VStack>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let result = compile_tsx_with_sink(tsx, Path::new("features.tsx"), &mut sink);
    let found: Vec<&AetherDiagnostic> =
        sink.diagnostics().iter().filter(|d| d.code == "AE1047").collect();
    assert_eq!(found.len(), 1, "{:#?}", sink.diagnostics());
    assert!(found[0].message.contains("`Icon` here is a local"), "{}", found[0].message);
    if let Ok(pb) = result {
        let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
        assert!(!format!("{:?}", screen.root()).contains("top-level Icon"));
    }
}

#[test]
fn test_a_function_expression_map_callback_renders_its_template() {
    // `.map(function (row) { … })` used to be passed over: an empty
    // repeater iterating `item`, with nothing said. Its parameters shadow
    // outer names as an arrow's do.
    let tsx = r#"
            export default function App() {
                const [items] = useState([{ name: "a" }]);
                const row = "outer";
                return (
                    <VStack id="root">
                        {items.map(function (row, i) { return <Text key={row.name} id="cell">{row.name}</Text>; })}
                    </VStack>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("list.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let each = screen.root().children().get(0).unwrap();
    assert_eq!(each.repeater().item_variable_name().to_str().unwrap(), "row");
    assert_eq!(each.repeater().index_variable_name().to_str().unwrap(), "i");
    assert_eq!(each.children().len(), 1, "{each:?}");
    let cell = format!("{:?}", each.children().get(0).unwrap());
    assert!(cell.contains("cell") && !cell.contains("outer"), "{cell}");
}

#[test]
fn test_a_map_callback_key_becomes_the_repeater_key() {
    // `key={row.id}` on the returned element is the repeater's per-item
    // identity, lowered in the callback's frame: `row` is the row, not the
    // outer constant of the same name. A callback with no key leaves the
    // repeater unkeyed (positional ids).
    let tsx = r#"
            export default function App() {
                const [items] = useState([{ id: "a", name: "A" }]);
                const row = "outer";
                return (
                    <VStack id="root">
                        {items.map((row) => <Text key={row.id} id="cell">{row.name}</Text>)}
                        {items.map((it) => <Text id="other">{it.name}</Text>)}
                    </VStack>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("list.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let keyed = screen.root().children().get(0).unwrap();
    assert!(keyed.repeater().has_key(), "{keyed:?}");
    // The key reads the row (`row.id`), never the outer constant.
    let key = format!("{:?}", keyed.repeater().key());
    assert!(key.contains("row") && key.contains("id") && !key.contains("outer"), "{key}");
    let unkeyed = screen.root().children().get(1).unwrap();
    assert!(!unkeyed.repeater().has_key(), "{unkeyed:?}");
}

#[test]
fn test_a_style_operand_is_only_the_entry_it_names() {
    // A table of stylesheet entries by name alone used to answer both:
    // `other.row` (no such entry) took `styles.row`, and so did a local
    // object that happens to be called `row`.
    let tsx = r#"
            const styles = StyleSheet.create({ row: { padding: 4 } });
            const other = StyleSheet.create({ box: { margin: 2 } });
            export default function App() {
                const row = { opacity: 0.5 };
                return (
                    <VStack id="root">
                        <Text id="named" style={styles.row}>a</Text>
                        <Text id="local" style={row}>b</Text>
                        <Text id="missing" style={other.row}>c</Text>
                    </VStack>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("styles.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let padding = |i: usize| root.children().get(i).unwrap().layout_style().padding().top().dp();
    assert_eq!((padding(0), padding(1), padding(2)), (4.0, 0.0, 0.0));
    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE1058" && d.message.contains("other.row")),
        "{:#?}",
        sink.diagnostics()
    );
}

#[test]
fn test_router_and_route_map_to_dedicated_node_types() {
    let tsx = r#"
            export default function Nav() {
                return (
                    <Router id="router" initialPath="/home">
                        <Route id="home" path="/home">
                            <Text>Home</Text>
                        </Route>
                    </Router>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let router = screen.root();
    assert_eq!(router.r#type(), layout_rust_proto::NodeType::Router);
    assert!(router.custom_type().is_empty());
    let route = router.children().get(0).unwrap();
    assert_eq!(route.r#type(), layout_rust_proto::NodeType::Route);
    assert!(route.custom_type().is_empty());
}

#[test]
fn test_repeater_unwraps_conditional_and_inline_literal_arrays() {
    let tsx = r#"
            export default function Lists() {
                const [todoList] = useState([]);
                const [filter] = useState('all');
                const todos = (todoList && todoList.length > 0) ? todoList : [{ id: 1, text: 'x', completed: false }];
                const activeTodos = todos.filter(t => !t.completed);
                const filteredTodos = filter === 'active' ? activeTodos : todos;
                return (
                    <VStack id="root">
                        {filteredTodos.map((todo) => (
                            <Text id="todo">{todo.text}</Text>
                        ))}
                        {['item_1', 'item_2'].map((id) => (
                            <Text id={id}>{id}</Text>
                        ))}
                    </VStack>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 3);
    let cond_each = root.children().get(0).unwrap();
    assert_eq!(cond_each.repeater().items_state_key().to_str().unwrap(), "todoList");
    let inline_0 = root.children().get(1).unwrap();
    assert_eq!(inline_0.r#type(), layout_rust_proto::NodeType::Text);
    assert_eq!(inline_0.id().to_str().unwrap(), "item_1");
    assert_eq!(inline_0.text_value().to_str().unwrap(), "item_1");
    let inline_1 = root.children().get(2).unwrap();
    assert_eq!(inline_1.r#type(), layout_rust_proto::NodeType::Text);
    assert_eq!(inline_1.id().to_str().unwrap(), "item_2");
    assert_eq!(inline_1.text_value().to_str().unwrap(), "item_2");
}

#[test]
fn test_bdi_defaults_to_auto_direction_and_bdo_preserves_explicit_dir() {
    let tsx = r#"
            export default function BidiDemo() {
                return (
                    <VStack id="root">
                        <bdi id="bdi_default">إيان</bdi>
                        <bdi id="bdi_ltr" dir="ltr">Ian</bdi>
                        <bdo id="bdo_rtl" dir="rtl">ABC-123</bdo>
                    </VStack>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    let bdi_default = root.children().get(0).unwrap();
    assert_eq!(bdi_default.semantic_tag(), layout_rust_proto::SemanticTag::Bdi);
    assert_eq!(
        bdi_default.layout_style().layout_direction(),
        layout_rust_proto::LayoutDirection::Auto
    );

    let bdi_ltr = root.children().get(1).unwrap();
    assert_eq!(bdi_ltr.semantic_tag(), layout_rust_proto::SemanticTag::Bdi);
    assert_eq!(bdi_ltr.layout_style().layout_direction(), layout_rust_proto::LayoutDirection::Ltr);

    let bdo_rtl = root.children().get(2).unwrap();
    assert_eq!(bdo_rtl.semantic_tag(), layout_rust_proto::SemanticTag::Bdo);
    assert_eq!(bdo_rtl.layout_style().layout_direction(), layout_rust_proto::LayoutDirection::Rtl);
}

#[test]
fn test_svg_animations_and_canvas_2d_lowering() {
    let tsx = r##"
        export default function GraphicsDemo() {
            const [speed] = useState(1.5);
            return (
                <VStack id="root">
                    <svg id="anim_svg" viewBox="0 0 200 200">
                        <circle cx={100 + Math.sin(t * speed) * 40} cy={pointer.y} r="16" fill="#3b82f6">
                            <animate attributeName="r" values="12;24;12" dur="1.5s" repeatCount="indefinite" calcMode="spline" keyTimes="0;0.5;1" keySplines="0.4 0 0.2 1; 0.4 0 0.2 1" />
                            <animateTransform attributeName="transform" type="rotate" from="0 100 100" to="360 100 100" dur="3000ms" repeatCount="indefinite" additive="sum" fill="freeze" />
                        </circle>
                    </svg>
                    <canvas
                        id="helix_canvas"
                        width={320}
                        height={180}
                        fps={120}
                        fallbackText="Interactive 2D Helix"
                        onDraw={(ctx, frame, state) => {
                            const w = frame.width, h = frame.height, t = frame.t;
                            ctx.clearRect(0, 0, w, h);
                            ctx.fillStyle = "#6366f1";
                            ctx.beginPath();
                            ctx.arc(w * 0.5 + Math.cos(t * state.speed) * 30, frame.pointer.y, 10, 0, Math.PI * 2);
                            ctx.fill();
                        }}
                    />
                </VStack>
            );
        }
    "##;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 2);

    let svg_node = root.children().get(0).unwrap();
    assert_eq!(svg_node.r#type(), layout_rust_proto::NodeType::Svg);
    let svg_elem = svg_node.svg_element();
    assert!(svg_elem.animate());
    assert_eq!(svg_elem.target_fps(), 120);
    let circle = svg_elem.children().get(0).unwrap();
    assert_eq!(circle.children().len(), 2);
    let anim = circle.children().get(0).unwrap();
    assert_eq!(anim.r#type(), layout_rust_proto::SvgElementType::Animate);
    assert_eq!(anim.attribute_name().to_str().unwrap(), "r");
    assert_eq!(anim.dur_ms(), 1500);
    assert_eq!(anim.repeat_count(), -1.0);
    assert_eq!(anim.calc_mode(), layout_rust_proto::SvgCalcMode::Spline);
    assert_eq!(anim.values().len(), 3);
    let anim_tr = circle.children().get(1).unwrap();
    assert_eq!(anim_tr.r#type(), layout_rust_proto::SvgElementType::AnimateTransform);
    assert_eq!(anim_tr.transform_type(), layout_rust_proto::SvgTransformType::Rotate);
    assert_eq!(anim_tr.dur_ms(), 3000);
    assert!(anim_tr.additive_sum());
    assert!(anim_tr.freeze_on_end());

    let canvas_node = root.children().get(1).unwrap();
    assert_eq!(canvas_node.r#type(), layout_rust_proto::NodeType::Canvas);
    let cfg = canvas_node.canvas_2d();
    assert!(cfg.animate());
    assert_eq!(cfg.target_fps(), 120);
    assert_eq!(cfg.draw_fn().to_str().unwrap(), "__ae_canvas_draw_1");
    let watch: Vec<String> =
        cfg.watch_keys().iter().map(|s| s.to_str().unwrap().to_string()).collect();
    assert_eq!(watch, vec!["speed".to_string()]);
    assert!(
        screen.script_module().to_str().unwrap().contains("__ae_canvas_draw_1"),
        "Canvas draw callback must be hoisted into script_module"
    );
}

#[test]
fn test_canvas_draw_rejects_side_effects_and_unsupported_apis() {
    let tsx = r##"
        export default function BadCanvas() {
            const [count, setCount] = useState(0);
            return (
                <canvas
                    id="bad"
                    onDraw={(ctx) => {
                        setCount(1);
                        ctx.drawImage(null, 0, 0);
                    }}
                />
            );
        }
    "##;
    let mut sink = DiagnosticSink::new();
    let _ = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("bad.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    );
    let codes: Vec<&str> = sink.diagnostics().iter().map(|d| d.code.as_str()).collect();
    assert!(
        codes.contains(&"AE2106"),
        "Expected AE2106 diagnostic for side effects / unsupported Canvas2D API, got: {:?}",
        sink.diagnostics()
    );
}

fn graphics_diag_codes(tsx: &str) -> Vec<String> {
    let mut sink = DiagnosticSink::new();
    let _ = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("graphics.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    );
    sink.diagnostics().iter().map(|d| d.code.clone()).collect()
}

#[test]
fn test_canvas_draw_rejects_legacy_signature_and_source_strings() {
    for draw in [
        "draw={(ctx, w, h, t) => { ctx.fillRect(0, 0, w, h); }}",
        "draw={(ctx, state, t) => { ctx.fillRect(0, 0, 1, 1); }}",
        "draw={(ctx, a, b, c, d) => { ctx.fillRect(0, 0, 1, 1); }}",
        "draw=\"ctx.fillRect(0, 0, 10, 10)\"",
    ] {
        let tsx =
            format!(r#"export default function C() {{ return (<canvas id="c" {draw} />); }}"#);
        let codes = graphics_diag_codes(&tsx);
        assert!(codes.iter().any(|c| c == "AE2106"), "{draw}: expected AE2106, got {codes:?}");
    }
    let ok = r#"export default function C() {
        return (<canvas id="c" draw={(ctx, frame, state, props) => { ctx.fillRect(0, 0, frame.width, 1); }} />);
    }"#;
    let codes = graphics_diag_codes(ok);
    assert!(!codes.iter().any(|c| c == "AE2106"), "valid draw fn refused: {codes:?}");
}

#[test]
fn test_smil_invalid_timing_reports_ae1066() {
    for attrs in [r#"dur="fast""#, r#"dur="0s""#, r#"begin="click""#, r#"repeatCount="-1""#] {
        let tsx = format!(
            r#"export default function S() {{
                return (<svg id="s" viewBox="0 0 10 10"><circle r="2"><animate attributeName="r" to="4" {attrs} /></circle></svg>);
            }}"#
        );
        let codes = graphics_diag_codes(&tsx);
        assert!(codes.iter().any(|c| c == "AE1066"), "{attrs}: expected AE1066, got {codes:?}");
    }
}

#[test]
fn test_smil_to_by_and_clock_values_lower_like_kotlin() {
    let tsx = r##"
        export default function S() {
            return (
                <svg id="s" viewBox="0 0 100 100">
                    <circle r="10">
                        <animate attributeName="r" to="20" dur="0.5min" />
                        <animate attributeName="cx" by="5" dur="1.25" begin="250ms" />
                        <animate attributeName="cy" from="2" by="3" dur="1500ms" />
                    </circle>
                    <linearGradient id="g">
                        <stop offset="0.5" stopColor="#ff0000" stopOpacity="0.5" />
                    </linearGradient>
                </svg>
            );
        }
    "##;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let svg = screen.root().svg_element();
    let circle = svg.children().get(0).unwrap();
    let values = |i: usize| -> Vec<String> {
        circle
            .children()
            .get(i)
            .unwrap()
            .values()
            .iter()
            .map(|v| v.to_str().unwrap().to_string())
            .collect()
    };

    // `to` alone animates from the element's own value ("").
    assert_eq!(values(0), vec!["".to_string(), "20".to_string()]);
    assert_eq!(circle.children().get(0).unwrap().dur_ms(), 30_000);

    // `by` alone is an additive 0 -> by animation.
    let by_only = circle.children().get(1).unwrap();
    assert_eq!(values(1), vec!["0".to_string(), "5".to_string()]);
    assert!(by_only.additive_sum());
    assert_eq!(by_only.dur_ms(), 1250);
    assert_eq!(by_only.begin_ms(), 250);

    // `from` + `by` folds to from -> from+by.
    assert_eq!(values(2), vec!["2".to_string(), "5".to_string()]);
    assert!(!circle.children().get(2).unwrap().additive_sum());

    // Gradient stops use the typed fields core reads.
    let stop = svg.children().get(1).unwrap().children().get(0).unwrap();
    assert!(stop.has_offset());
    assert!(stop.has_stop_color());
    assert!(stop.has_stop_opacity());
}

#[test]
fn test_top_level_arrow_and_function_expression_components_inline() {
    let lib = r#"
        export const Chip = ({ label }) => <Text id="chip">{label}</Text>;
        export default ({ title }) => <Text id="banner">{title}</Text>;
    "#;
    let main = r#"
        import Banner, { Chip } from './lib';
        const Badge = ({ tone = 'info', children }) => (
            <Box id="badge" className={tone}>{children}</Box>
        );
        const Card = function({ heading }) {
            const prefix = 'Card: ';
            return <Text id="card">{prefix + heading}</Text>;
        };
        export default function App() {
            return (
                <VStack id="root">
                    <Badge><Text id="btxt">New</Text></Badge>
                    <Card heading="Stats" />
                    <Chip label="Tag" />
                    <Banner title="Welcome" />
                </VStack>
            );
        }
    "#;
    let files = [("/app/main.tsx", main), ("/app/lib.tsx", lib)];
    let (pb, diagnostics) = super::modules::compile_app(&files, CompilerProfile::Strict);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 4);
    assert_eq!(root.children().get(0).unwrap().id().to_str().unwrap(), "badge");
    assert_eq!(root.children().get(1).unwrap().id().to_str().unwrap(), "card");
    assert_eq!(root.children().get(2).unwrap().id().to_str().unwrap(), "chip");
    assert_eq!(root.children().get(3).unwrap().id().to_str().unwrap(), "banner");
}

#[test]
fn test_early_return_guards_in_component_body_desugar_to_conditional_branches() {
    let tsx = r#"
        function StatusCard({ error, ready }) {
            if (error) return null;
            if (!ready) {
                const msg = 'Loading...';
                return <Text id="loading">{msg}</Text>;
            }
            const label = 'Ready!';
            return <Text id="ready">{label}</Text>;
        }
        export default function App() {
            const [err] = useState(false);
            const [rdy] = useState(true);
            return (
                <Box id="root">
                    <StatusCard error={err} ready={rdy} />
                </Box>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("early_return.tsx"),
        &mut sink,
        CompilerProfile::Strict,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    // `if (error) return null;` produces no branch node, `!ready` produces
    // `#loading`, and the main return produces `#ready`, both gated by `conditional_render`.
    assert_eq!(root.children().len(), 2);
    let loading = root.children().get(0).unwrap();
    let ready = root.children().get(1).unwrap();
    assert_eq!(loading.id().to_str().unwrap(), "loading");
    assert_eq!(ready.id().to_str().unwrap(), "ready");
    assert!(loading
        .state_bindings()
        .iter()
        .any(|b| aether_style_kv::effective_binding_key(b) == SPEC_CONDITIONAL_RENDER));
    assert!(ready
        .state_bindings()
        .iter()
        .any(|b| aether_style_kv::effective_binding_key(b) == SPEC_CONDITIONAL_RENDER));
}

#[test]
fn test_static_array_map_unrolls_with_element_and_index_bindings() {
    let tsx = r#"
        const TABS = {
            all: 'All',
            active: 'Active',
        };
        export default function App() {
            const [selected, setSelected] = useState('all');
            return (
                <HStack id="tabs">
                    {Object.entries(TABS).map(([id, label], idx) => {
                        const isSelected = selected === id;
                        return (
                            <Button
                                key={id}
                                id={id}
                                onTap={() => setSelected(id)}
                            >
                                <Text id="lbl">{isSelected ? `*${label}` : label}</Text>
                            </Button>
                        );
                    })}
                </HStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("static_map.tsx"),
        &mut sink,
        CompilerProfile::Strict,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    // Unrolled at compile time into 2 Button children (not a NodeType::Each repeater)
    assert_eq!(root.children().len(), 2);
    let btn0 = root.children().get(0).unwrap();
    let btn1 = root.children().get(1).unwrap();
    assert_eq!(btn0.r#type(), layout_rust_proto::NodeType::Button);
    assert_eq!(btn0.id().to_str().unwrap(), "all");
    assert_eq!(btn1.id().to_str().unwrap(), "active");
    let cmd0 = btn0.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(
        cmd0.set_state_params().value_expr().const_expr().string_value().to_str().unwrap(),
        "all"
    );
    let cmd1 = btn1.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(
        cmd1.set_state_params().value_expr().const_expr().string_value().to_str().unwrap(),
        "active"
    );
}

#[test]
fn test_repeater_callback_destructuring_and_const_preamble() {
    let tsx = r#"
        export default function App() {
            const [users] = useState([
                { id: 'u1', profile: { name: 'Ada' }, role: 'admin' },
            ]);
            return (
                <VStack id="list">
                    {users.map(({ id, profile: { name }, role = 'member' }) => {
                        const badge = `${name} (${role})`;
                        return <Text key={id} id="row">{badge}</Text>;
                    })}
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("repeater_destruct.tsx"),
        &mut sink,
        CompilerProfile::Strict,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let each = screen.root().children().get(0).unwrap();
    assert_eq!(each.r#type(), layout_rust_proto::NodeType::Each);
    assert!(each.repeater().has_key());
    let row = each.children().get(0).unwrap();
    let atoms = binding_atoms(&row, "value");
    assert!(atoms.iter().any(|a| a == "id:_item.profile.name"), "{atoms:?}");
    assert!(atoms.iter().any(|a| a == "id:_item.role"), "{atoms:?}");
}

/// Compiles `tsx` (permissive, scripting on): the screen, when the compile
/// produced one, and every finding.
fn compile_permissive(tsx: &str) -> (Option<UIScreen>, Vec<AetherDiagnostic>) {
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_profile_scripting_and_trust(
        tsx,
        Path::new("components.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
        true,
        false,
    );
    let screen = pb.ok().map(|pb| UIScreen::parse(&pb).expect("Protobuf parse failed"));
    (screen, sink.diagnostics().to_vec())
}

/// Every node under (and including) `node`, depth first.
fn all_nodes<'v>(
    node: layout_rust_proto::UINodeView<'v>,
    out: &mut Vec<layout_rust_proto::UINodeView<'v>>,
) {
    out.push(node);
    for child in node.children().iter() {
        all_nodes(child, out);
    }
}

/// Does `node` carry a `conditional_render` binding?
fn is_guarded(node: &layout_rust_proto::UINodeView<'_>) -> bool {
    node.state_bindings()
        .iter()
        .any(|b| aether_style_kv::effective_binding_key(b) == SPEC_CONDITIONAL_RENDER)
}

#[test]
fn test_switch_on_a_prop_passed_under_its_own_name_compiles() {
    // M2 audit: `<Switchy mode={mode} />` with `switch (mode)` in Switchy
    // resolved `mode` to the prop, whose value is the caller's `mode`,
    // which it resolved in Switchy's scope again -- a stack overflow.
    let tsx = r#"
        function Switchy({ mode }) {
            switch (mode) {
                case 'a': return <Text id="a">A</Text>;
                default: return <Text id="d">D</Text>;
            }
        }
        export default function App() {
            const [mode] = useState('a');
            return <Box id="root"><Switchy mode={mode} /><Switchy mode="a" /></Box>;
        }
    "#;
    let (screen, diagnostics) = compile_permissive(tsx);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let screen = screen.expect("compiles");
    let root = screen.root();
    let ids: Vec<String> =
        root.children().iter().map(|c| c.id().to_str().unwrap().to_string()).collect();
    // The state-driven instance keeps both cases, guarded; the static one
    // folds to its `case 'a'` alone.
    assert_eq!(ids.len(), 3, "{ids:?}");
    assert!(is_guarded(&root.children().get(0).unwrap()));
    assert!(is_guarded(&root.children().get(1).unwrap()));
    assert!(!is_guarded(&root.children().get(2).unwrap()), "{:?}", root.children().get(2));
}

#[test]
fn test_locals_of_components_that_are_never_rendered_are_not_reported() {
    // M2 audit: AE1051 fired for the locals (including branch-local
    // `const`s) of a component that is declared but never rendered: the
    // identifier audit saw a body the walk never lowered.
    let tsx = r#"
        function Unused({ items }) {
            const count = items.length;
            return <Text id="count">{count}</Text>;
        }
        function Branchy({ cond }) {
            if (cond) {
                const label = 'A';
                return <Text id="ba">{label}</Text>;
            }
            const other = 'B';
            return <Text id="bb">{other}</Text>;
        }
        export default function App() {
            const [cond] = useState(true);
            return <Box id="root"><Branchy cond={cond} /></Box>;
        }
    "#;
    let (_, diagnostics) = compile_permissive(tsx);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

#[test]
fn test_hooks_after_a_guard_warn_and_hooks_in_a_branch_are_errors() {
    // M2: guards made it possible to write a hook after an early return
    // (a warning: it runs, but React would not run it on every render) or
    // inside a returning branch (an error: the branch has no state of its
    // own).
    let tsx = r#"
        function Late({ error }) {
            if (error) return <Text id="e">{error}</Text>;
            const [n] = useState(0);
            return <Text id="n">{n}</Text>;
        }
        function InBranch({ flag }) {
            if (flag) {
                const [m] = useState(1);
                return <Text id="m">{m}</Text>;
            }
            return <Text id="z">z</Text>;
        }
        export default function App() {
            const [error] = useState('');
            const [flag] = useState(true);
            return <Box id="root"><Late error={error} /><InBranch flag={flag} /></Box>;
        }
    "#;
    let (_, diagnostics) = compile_permissive(tsx);
    let hooks: Vec<&AetherDiagnostic> = diagnostics
        .iter()
        .filter(|d| d.code == "AE1071" && d.message.contains("useState"))
        .collect();
    assert_eq!(hooks.len(), 2, "{diagnostics:?}");
    assert_eq!(hooks[0].severity, aether_web_ssr::DiagnosticSeverity::Warning, "{:?}", hooks[0]);
    assert!(hooks[0].message.contains("after an early `return`"), "{:?}", hooks[0]);
    assert_eq!(hooks[1].severity, aether_web_ssr::DiagnosticSeverity::Error, "{:?}", hooks[1]);
}

#[test]
fn test_component_passed_as_a_prop_renders_at_the_tag() {
    // M4: `<Icon />` where `Icon` is a prop: passed directly, forwarded two
    // levels, defaulted in the destructuring, chosen by a ternary in the
    // caller, and chosen by a local `const`.
    let tsx = r#"
        function StarIcon({ size }) { return <Text id="star">{`star ${size}`}</Text>; }
        function CheckIcon({ size }) { return <Text id="check">{`check ${size}`}</Text>; }
        function PlusIcon({ size }) { return <Text id="plus">{`plus ${size}`}</Text>; }
        function ActionButton({ icon: Icon = PlusIcon, label }) {
            return <Button id={`btn_${label}`}><Icon size={16} /><Text>{label}</Text></Button>;
        }
        function Middle({ icon }) { return <ActionButton icon={icon} label="mid" />; }
        function Outer({ icon }) { return <Middle icon={icon} />; }
        export default function App() {
            const [saved] = useState(false);
            const Icon = saved ? CheckIcon : PlusIcon;
            return (
                <Box id="root">
                    <ActionButton icon={StarIcon} label="star" />
                    <Outer icon={StarIcon} />
                    <ActionButton label="default" />
                    <ActionButton icon={saved ? CheckIcon : PlusIcon} label="ternary" />
                    <Icon size={12} />
                </Box>
            );
        }
    "#;
    let (screen, diagnostics) = compile_permissive(tsx);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let screen = screen.expect("compiles");
    let root = screen.root();
    // The icon ids each instance renders, with whether each is guarded.
    let icons_under = |node: layout_rust_proto::UINodeView<'_>| -> Vec<(String, bool)> {
        let mut nodes = Vec::new();
        all_nodes(node, &mut nodes);
        nodes
            .iter()
            .filter_map(|n| {
                let id = n.id().to_str().unwrap();
                ["star", "check", "plus"]
                    .iter()
                    .find(|icon| {
                        id == **icon
                            || id.ends_with(&format!("_{icon}"))
                            || id.ends_with(&format!("/{icon}"))
                    })
                    .map(|icon| (icon.to_string(), is_guarded(n)))
            })
            .collect()
    };
    let children: Vec<_> = root.children().iter().collect();
    assert_eq!(children.len(), 6, "{root:?}");
    assert_eq!(icons_under(children[0]), vec![("star".to_string(), false)]);
    assert_eq!(icons_under(children[1]), vec![("star".to_string(), false)]);
    assert_eq!(icons_under(children[2]), vec![("plus".to_string(), false)]);
    assert_eq!(
        icons_under(children[3]),
        vec![("check".to_string(), true), ("plus".to_string(), true)]
    );
    // `const Icon = saved ? CheckIcon : PlusIcon` at the root: both,
    // guarded, as siblings.
    assert_eq!(icons_under(children[4]), vec![("check".to_string(), true)]);
    assert_eq!(icons_under(children[5]), vec![("plus".to_string(), true)]);
}

#[test]
fn test_semantic_icon_element_lowering() {
    let tsx = r##"
        export default function App() {
            return (
                <HStack id="toolbar">
                    <Icon id="more_icon" name="overflow" size={24} color="#007AFF" />
                    <Icon id="token_icon" name="$sys.icon.share" size="lg" />
                </HStack>
            );
        }
    "##;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 2);

    let more_icon = root.children().get(0).unwrap();
    assert_eq!(more_icon.r#type(), layout_rust_proto::NodeType::Icon);
    assert!(more_icon.custom_type().is_empty());
    assert_eq!(more_icon.text_value().to_str().unwrap(), "overflow");
    assert_eq!(more_icon.form_field_name().to_str().unwrap(), "overflow");
    assert_eq!(more_icon.layout_style().width().dp(), 24.0);
    assert_eq!(more_icon.layout_style().height().dp(), 24.0);
    assert_eq!(more_icon.layout_style().text_style().color().argb(), 0xFF007AFF);

    let token_icon = root.children().get(1).unwrap();
    assert_eq!(token_icon.r#type(), layout_rust_proto::NodeType::Icon);
    assert!(token_icon.custom_type().is_empty());
    assert_eq!(token_icon.text_value().to_str().unwrap(), "$sys.icon.share");
    assert_eq!(token_icon.size(), layout_rust_proto::ComponentSize::Lg);
    assert_eq!(token_icon.layout_style().width().dp(), 24.0);
    assert_eq!(token_icon.layout_style().height().dp(), 24.0);
    assert_eq!(token_icon.layout_style().text_style().font_size().dp(), 24.0);
}

#[test]
fn test_adaptive_control_placement_slots_lowering() {
    let tsx = r#"
        import { AppBar, DialogActions } from 'aether';
        export default function App() {
            const [count, setCount] = useState(0);
            const [open, setOpen] = useState(true);
            const [glass, setGlass] = useState("regular");
            return (
                <Screen
                    title="Items"
                    primaryAction={{
                        icon: "add",
                        label: "New Item",
                        onPress: () => setCount(count + 1),
                    }}
                >
                    <AppBar
                        id="top_bar"
                        surfaceMaterial={glass}
                        primaryAction={{
                            icon: "share",
                            label: "Share",
                            onPress: () => setCount(count + 2),
                        }}
                    >
                        <Text>Header</Text>
                    </AppBar>
                    <Dialog
                        id="confirm_dlg"
                        visibleKey="open"
                        confirmLabel="Deploy"
                        cancelLabel="Cancel"
                        onConfirm={() => setCount(count + 10)}
                        onCancel={() => setOpen(false)}
                    >
                        <DialogActions id="dlg_actions">
                            <Button id="btn_confirm" variant="primary" onClick={() => setCount(1)}>Confirm</Button>
                            <Button id="btn_cancel" variant="secondary" onClick={() => setOpen(false)}>Cancel</Button>
                        </DialogActions>
                    </Dialog>
                </Screen>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.r#type(), layout_rust_proto::NodeType::Screen);
    assert!(root.custom_type().is_empty());
    assert_eq!(
        root.component_props().get("primaryActionIcon").unwrap().string_value().to_str().unwrap(),
        "add"
    );
    assert_eq!(
        root.component_props().get("primaryActionLabel").unwrap().string_value().to_str().unwrap(),
        "New Item"
    );
    assert!(
        root.actions().iter().any(|a| a.trigger().to_str().unwrap() == "onPrimaryAction"),
        "Screen must lower primaryAction.onPress as an onPrimaryAction trigger"
    );

    let app_bar = root.children().get(0).unwrap();
    assert_eq!(app_bar.r#type(), layout_rust_proto::NodeType::AppBar);
    assert!(app_bar.custom_type().is_empty());
    assert!(
        app_bar
            .style_overrides()
            .iter()
            .any(|o| o.field() == layout_rust_proto::StyleField::SurfaceMaterial),
        "AppBar must bind style properties like surfaceMaterial to StyleOverride"
    );
    assert_eq!(
        app_bar
            .component_props()
            .get("primaryActionIcon")
            .unwrap()
            .string_value()
            .to_str()
            .unwrap(),
        "share"
    );
    assert!(
        app_bar.actions().iter().any(|a| a.trigger().to_str().unwrap() == "onPrimaryAction"),
        "AppBar must lower primaryAction.onPress as an onPrimaryAction trigger"
    );

    let dialog = root.children().get(1).unwrap();
    assert_eq!(dialog.r#type(), layout_rust_proto::NodeType::Dialog);
    assert_eq!(
        dialog.component_props().get("confirmText").unwrap().string_value().to_str().unwrap(),
        "Deploy"
    );
    assert_eq!(
        dialog.component_props().get("dismissText").unwrap().string_value().to_str().unwrap(),
        "Cancel"
    );
    assert!(dialog.actions().iter().any(|a| a.trigger().to_str().unwrap() == "onConfirm"));
    assert!(dialog.actions().iter().any(|a| a.trigger().to_str().unwrap() == "onCancel"));

    let dialog_actions = dialog.children().get(0).unwrap();
    assert_eq!(dialog_actions.r#type(), layout_rust_proto::NodeType::DialogActions);
    assert!(dialog_actions.custom_type().is_empty());
    assert_eq!(dialog_actions.children().len(), 2);
    // Authored as [Confirm (primary), Cancel (secondary)] -> normalized to [Cancel, Confirm]
    let first_btn = dialog_actions.children().get(0).unwrap();
    let second_btn = dialog_actions.children().get(1).unwrap();
    assert_eq!(first_btn.id().to_str().unwrap(), "btn_cancel");
    assert_eq!(second_btn.id().to_str().unwrap(), "btn_confirm");
}

#[test]
fn jsx_text_decodes_html_character_entities() {
    let tsx = r#"
        export default function EntityDemo() {
            return (
                <div>
                    <p>
                        The &lt;ThreeLive&gt; &amp; &apos;canvas&apos; &#x2014; &#65;
                    </p>
                    <p>
                        Prefix <code>&lt;CameraView&gt;</code> suffix
                    </p>
                </div>
            );
        }
    "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let p1 = root.children().get(0).unwrap();
    assert_eq!(p1.text_value().to_str().unwrap(), "The <ThreeLive> & 'canvas' \u{2014} A");

    let p2 = root.children().get(1).unwrap();
    assert_eq!(p2.text_value().to_str().unwrap(), "Prefix <CameraView> suffix");
    assert_eq!(p2.styled_runs().len(), 1);
    let run = p2.styled_runs().get(0).unwrap();
    assert_eq!(run.start_index(), 7);
    assert_eq!(run.length(), 12);
}

#[test]
fn inline_values_join_their_text_but_markup_and_render_nothing_values_do_not() {
    let tsx = r#"
            export default function Feed() {
                const [items, setItems] = useState([{ id: 1, at: '4m' }]);
                const [open, setOpen] = useState(false);
                const n = 3;
                return (
                    <div>
                        <div>Reported {items[0].at} ago</div>
                        <div>Count: {n.toFixed(0)} items</div>
                        <div>Open: {open && 'yes'}</div>
                        <div>Rows {items.map((it) => <span key={it.id}>{it.at}</span>)}</div>
                        <div>{items.length}</div>
                    </div>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let child = |i: usize| root.children().get(i).unwrap();
    // `Reported {at} ago`: one bound text node.
    assert_eq!(child(0).children().len(), 1);
    assert!(!child(0).children().get(0).unwrap().state_bindings().is_empty());
    // A formatting call is a value too.
    assert_eq!(child(1).children().len(), 1);
    // `&&` can render nothing, and `.map` renders markup: neither joins the text.
    assert!(child(2).children().len() >= 2);
    assert!(child(3).children().len() >= 2);
    // A value with no text around it lowers as before.
    assert_eq!(child(4).children().len(), 1);
}

#[test]
fn adjacent_static_children_of_a_container_join_into_one_text_node() {
    let tsx = r#"
            export default function CameraSwitch() {
                const [side, setSide] = useState('back');
                return (
                    <VStack>
                        <Button onClick={() => setSide('front')}>
                            Switch to {side === 'back' ? 'Front' : 'Back'}{' '}
                            Camera
                        </Button>
                        <Box>
                            {'a'}{1}
                            {/* a comment renders nothing */}
                            b
                            <Text>x</Text>
                            {' '}
                        </Box>
                    </VStack>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let texts = |node: layout_rust_proto::UINodeView<'_>| -> Vec<String> {
        node.children()
            .iter()
            .map(|c| {
                if c.state_bindings().is_empty() {
                    c.text_value().to_str().unwrap().to_owned()
                } else {
                    "<bound>".to_owned()
                }
            })
            .collect()
    };

    // Text and the inline value between it are one text node bound to their
    // concatenation, as the browser draws them on one line.
    let button = root.children().get(0).unwrap();
    assert_eq!(button.r#type(), layout_rust_proto::NodeType::Button);
    assert_eq!(texts(button), ["<bound>"]);
    let text = button.children().get(0).unwrap();
    let bound = format!("{:?}", text.state_bindings().get(0).unwrap().ast());
    assert!(bound.contains("Switch to ") && bound.contains(" Camera"), "{bound}");

    // Literals, a comment and text join until an element ends the run.
    let boxed = root.children().get(1).unwrap();
    assert_eq!(texts(boxed), ["a1b", "x", " "]);
    assert!(boxed.children().iter().all(|c| c.r#type() == layout_rust_proto::NodeType::Text));
}

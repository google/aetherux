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

//! Host elements: their node types, semantic tags and roles (links, sectioning and list
//! elements, `<picture>`, media, HTML spellings, labels, the router, `bdi` / `bdo`, icons,
//! adaptive control placement).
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
fn dialog_on_open_change_and_on_close_lower_as_actions() {
    let tsx = r#"
        export default function App() {
            const [selected, setSelected] = useState("a");
            const [closed, setClosed] = useState(false);
            const [drawerOpen, setDrawerOpen] = useState(true);
            return (
                <Box id="root">
                    <Dialog
                        id="dlg"
                        open={selected !== ""}
                        onOpenChange={(open) => { if (!open) setSelected(""); }}
                        onClose={() => setClosed(true)}
                    >
                        <Text>Hi</Text>
                    </Dialog>
                    <Drawer id="drw" open={drawerOpen} onOpenChange={setDrawerOpen}>
                        <Text>Nav</Text>
                    </Drawer>
                </Box>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();
    let dlg = root.children().get(0).unwrap();
    let on_open = dlg
        .actions()
        .iter()
        .find(|a| a.trigger().to_str() == Ok("onOpenChange"))
        .expect("onOpenChange action");
    assert_eq!(on_open.commands().len(), 1);
    let open_cmd = on_open.commands().get(0).unwrap();
    assert_eq!(open_cmd.r#type(), CommandType::SetState);
    assert_eq!(open_cmd.set_state_params().key().to_str(), Ok("selected"));
    // `if (!open) setSelected("")` folds to a conditional SetState reading `$event.value`.
    let val_expr = open_cmd.set_state_params().value_expr();
    assert!(format!("{val_expr:?}").contains("$event.value"), "got {val_expr:?}");

    let on_close = dlg
        .actions()
        .iter()
        .find(|a| a.trigger().to_str() == Ok("onClose"))
        .expect("onClose action");
    assert_eq!(on_close.commands().len(), 1);
    assert_eq!(on_close.commands().get(0).unwrap().r#type(), CommandType::SetState);

    let drw = root.children().get(1).unwrap();
    let drw_open = drw
        .actions()
        .iter()
        .find(|a| a.trigger().to_str() == Ok("onOpenChange"))
        .expect("drawer onOpenChange action");
    let cmd = drw_open.commands().get(0).unwrap();
    assert_eq!(cmd.r#type(), CommandType::SetState);
    assert_eq!(cmd.set_state_params().key().to_str(), Ok("drawerOpen"));
}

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
use layout_rust_proto::CommandType;

#[test]
fn test_slugify() {
    assert_eq!(slugify("Hello World!"), "hello-world");
    assert_eq!(slugify("1. Getting Started (v2.0)"), "1-getting-started-v2-0");
    assert_eq!(slugify("Aether UX / Protobuf"), "aether-ux-protobuf");
}

#[test]
fn test_extract_markdown_metadata_and_comments_in_frontmatter() {
    let md = r#"---
# Copyright 2026 Google LLC
title: "Architecture Guide"
description: "Deep dive into Aether --- internals"
tags: [rust, protobuf, ssr]
---

# Architecture Guide

Intro text here.

## Zero-Copy Pipeline {#custom-zero-copy}
Details about zero-copy.

### Performance
Sub-millisecond latency.

### Performance
Second performance section gets deduplicated slug.
"#;
    let mut sink = DiagnosticSink::new();
    let (meta_fm, _) = extract_frontmatter_with_sink(md, "architecture.md", &mut sink);
    assert!(
        sink.diagnostics.is_empty(),
        "YAML # comments and --- inside values must not trigger AE3001"
    );
    assert_eq!(meta_fm.description, "Deep dive into Aether --- internals");

    let (meta, _body) = extract_markdown_metadata(md);
    assert_eq!(meta.title, "Architecture Guide");
    assert_eq!(meta.tags, vec!["rust", "protobuf", "ssr"]);
    assert_eq!(meta.headings.len(), 3);
    assert_eq!(meta.headings[0].id, "custom-zero-copy");
    assert_eq!(meta.headings[0].level, 2);
    assert_eq!(meta.headings[1].id, "performance");
    assert_eq!(meta.headings[1].level, 3);
    assert_eq!(meta.headings[2].id, "performance-1");
    assert_eq!(meta.headings[2].level, 3);
}

#[test]
fn test_markdown_ast_lowering_headings_and_paragraphs() {
    let md = r#"# Main Title

Welcome to **Aether** with *inline* `code`.

## Section One
Paragraph two.
"#;
    let nodes = convert_markdown_to_uinodes(md, "/docs");
    assert_eq!(nodes.len(), 3);

    let p1 = &nodes[0];
    assert_eq!(p1.r#type(), NodeType::Text);
    assert_eq!(p1.semantic_tag(), SemanticTag::P);
    assert_eq!(
        p1.text_value(),
        "",
        "Mixed inline content must normalize leading text into children"
    );
    assert!(!p1.children().is_empty());
    assert_eq!(p1.children().get(0).unwrap().text_value(), "Welcome to ");

    let h2 = &nodes[1];
    assert_eq!(h2.id(), "section-one");
    assert_eq!(h2.semantic_tag(), SemanticTag::H2);
    assert_eq!(h2.text_value(), "Section One");
    assert_eq!(h2.a11y_heading_level(), 2);
}

#[test]
fn test_markdown_tables_and_lists_cross_platform_schema() {
    let md = r#"
| Col 1 | Col 2 |
| :--- | ---: |
| Cell A | Cell B |

1. First ordered
2. Second ordered

- [x] Done task
- [ ] Todo task
"#;
    let nodes = convert_markdown_to_uinodes(md, "/docs");
    let table =
        nodes.iter().find(|n| n.semantic_tag() == SemanticTag::Table).expect("Expected table node");
    assert_eq!(table.r#type(), NodeType::Stack);
    assert_eq!(table.a11y_role(), "table");

    let thead = table
        .children()
        .iter()
        .find(|n| n.semantic_tag() == SemanticTag::Thead)
        .expect("Expected thead");
    assert_eq!(thead.r#type(), NodeType::Stack);

    let tr =
        thead.children().iter().find(|n| n.semantic_tag() == SemanticTag::Tr).expect("Expected tr");
    assert_eq!(tr.r#type(), NodeType::Stack);
    assert_eq!(tr.layout_style().direction(), layout_rust_proto::StackDirection::Horizontal);

    let th =
        tr.children().iter().find(|n| n.semantic_tag() == SemanticTag::Th).expect("Expected th");
    assert_eq!(th.r#type(), NodeType::Text);
    assert_eq!(th.text_value(), "Col 1");
    assert_eq!(th.table_cell().scope(), TableHeaderScope::Col);
    assert_eq!(th.layout_style().text_style().text_align(), layout_rust_proto::CssTextAlign::Left);

    let th2 = tr.children().get(1).expect("Expected second th");
    assert_eq!(th2.r#type(), NodeType::Text);
    assert_eq!(th2.text_value(), "Col 2");
    assert_eq!(
        th2.layout_style().text_style().text_align(),
        layout_rust_proto::CssTextAlign::Right
    );

    let tbody = table
        .children()
        .iter()
        .find(|n| n.semantic_tag() == SemanticTag::Tbody)
        .expect("Expected synthesized tbody");
    assert_eq!(tbody.r#type(), NodeType::Stack);
    let body_tr = tbody.children().get(0).expect("Expected body tr");
    let td1 = body_tr.children().get(0).expect("Expected first td");
    let td2 = body_tr.children().get(1).expect("Expected second td");
    assert_eq!(td1.r#type(), NodeType::Text);
    assert_eq!(td1.text_value(), "Cell A");
    assert_eq!(td2.r#type(), NodeType::Text);
    assert_eq!(td2.text_value(), "Cell B");

    let ol = nodes.iter().find(|n| n.semantic_tag() == SemanticTag::Ol).expect("Expected ol node");
    assert_eq!(ol.r#type(), NodeType::Stack);
    assert_eq!(ol.list_marker().style(), ListMarkerStyle::Decimal);
    assert_eq!(ol.list_marker().start(), 1);
    assert_ne!(
        ol.children().get(0).unwrap().id(),
        ol.children().get(1).unwrap().id(),
        "Ordered list items must have distinct non-empty IDs for Android numbering"
    );
    // Tight list items must keep `li.text_value` empty (`<li>` is `NodeType::Box`, where
    // `text_value` means `<li value="N">` numbering on mobile) and place text in a
    // `NodeType::Text` child so Web SSR renders it inside `<li>`.
    for (li_node, expected_text) in [
        (ol.children().get(0).unwrap(), "First ordered"),
        (ol.children().get(1).unwrap(), "Second ordered"),
    ] {
        assert!(
            li_node.text_value().is_empty(),
            "li.text_value must remain empty on NodeType::Box list items"
        );
        assert_eq!(li_node.children().len(), 1);
        assert_eq!(li_node.children().get(0).unwrap().r#type(), NodeType::Text);
        assert_eq!(li_node.children().get(0).unwrap().text_value(), expected_text);
    }

    let ul = nodes.iter().find(|n| n.semantic_tag() == SemanticTag::Ul).expect("Expected ul node");
    assert_eq!(ul.r#type(), NodeType::Stack);
    let li =
        ul.children().iter().find(|n| n.semantic_tag() == SemanticTag::Li).expect("Expected li");
    let checkbox = li
        .children()
        .iter()
        .find(|c| c.r#type() == NodeType::Checkbox)
        .expect("Expected typed NodeType::Checkbox");
    assert!(checkbox.checked());
    assert!(checkbox.disabled());
    assert!(checkbox.read_only());
}

#[test]
fn test_markdown_mermaid_card_pure_svg_element_without_html_source() {
    let md = r#"
```mermaid
graph TD
  A[Client] --> B[Server]
```
"#;
    let nodes = convert_markdown_to_uinodes(md, "/docs");
    assert_eq!(nodes.len(), 1);
    let card = &nodes[0];
    assert_eq!(card.r#type(), NodeType::Stack);
    assert!(card.class_selectors().iter().any(|c| c == "ae-doc-card"));

    let svg_viewport = card
        .children()
        .iter()
        .find(|c| c.r#type() == NodeType::Svg)
        .expect("Expected NodeType::Svg viewport");
    assert!(
        svg_viewport.html_source().is_empty(),
        "Mermaid SVG node must not populate html_source"
    );
    assert!(svg_viewport.has_svg_element());
    assert!(svg_viewport
        .state_bindings()
        .iter()
        .any(|b| b.field() == layout_rust_proto::BindingField::ConditionalRender));

    let source_details = card
        .children()
        .iter()
        .find(|c| c.semantic_tag() == SemanticTag::Details)
        .expect("Expected mermaid source details node");
    assert!(source_details
        .state_bindings()
        .iter()
        .any(|b| b.field() == layout_rust_proto::BindingField::ConditionalRender));
}

#[test]
fn test_markdown_links_and_images_alt_text_capture() {
    let md = "See ![Hero Image](https://example.com/hero.png \"Hero Tooltip\") and visit [API Reference](/docs/api).";
    let nodes = convert_markdown_to_uinodes(md, "/docs");
    assert!(!nodes.is_empty());
    let p = &nodes[0];

    let img = p
        .children()
        .iter()
        .find(|c| c.r#type() == NodeType::Image && c.url() == "https://example.com/hero.png")
        .expect("Expected Image node");
    assert_eq!(img.image_alt(), "Hero Image");
    assert_eq!(img.node_title(), "Hero Tooltip");
    assert_eq!(img.loading_strategy(), LoadingStrategy::Lazy);

    // Ensure "Hero Image" did NOT leak as a sibling text node
    let leaked =
        p.children().iter().any(|c| c.r#type() == NodeType::Text && c.text_value() == "Hero Image");
    assert!(!leaked, "Image alt text must not leak into visible paragraph text");

    let has_link =
        p.children().iter().any(|c| c.semantic_tag() == SemanticTag::A && !c.actions().is_empty());
    assert!(has_link, "Expected link node with navigation action");
}

#[test]
fn test_external_links_route_through_the_typed_link_handoff_not_navigate() {
    let md = "Visit [External](https://example.com/page) then [Internal](/docs/api).";
    let nodes = convert_markdown_to_uinodes(md, "/docs");
    let p = &nodes[0];

    let links: Vec<_> =
        p.children().iter().filter(|c| c.semantic_tag() == SemanticTag::A).collect();
    assert_eq!(links.len(), 2, "Expected one external and one internal link");

    let external = links
        .iter()
        .find(|l| l.url() == "https://example.com/page")
        .expect("Expected external link node");
    // The typed `url` + `target_context` pair is what every runtime reads to
    // hand an absolute URL to the platform browser. A sibling `Navigate`
    // would shadow that handoff, because mobile only falls back to the typed
    // link when the tap carries no navigate command (Android
    // `AetherHost.kt:2417`, iOS `AetherHost.swift:1853`).
    assert!(
        external.actions().is_empty(),
        "An in-app Navigate would suppress the platform external-link handoff"
    );
    assert_eq!(external.target_context(), TargetContext::New);
    assert_eq!(external.link_relations(), "noopener noreferrer");

    let internal =
        links.iter().find(|l| l.url() == "/docs/api").expect("Expected internal link node");
    assert!(!internal.actions().is_empty(), "In-app routes must still navigate through the router");
}

#[test]
fn test_task_list_items_suppress_the_inherited_bullet() {
    let md = "- [x] Done item\n- [ ] Pending item\n";
    let nodes = convert_markdown_to_uinodes(md, "/docs");
    let list =
        nodes.iter().find(|n| n.semantic_tag() == SemanticTag::Ul).expect("Expected a Ul node");

    for item in list.children().iter().filter(|c| c.semantic_tag() == SemanticTag::Li) {
        // The checkbox is the marker; a bullet must not also be drawn.
        assert_eq!(
            item.list_marker().style(),
            ListMarkerStyle::None,
            "Task list items must explicitly suppress the inherited bullet"
        );
        assert!(
            item.children().iter().any(|c| c.r#type() == NodeType::Checkbox),
            "Task list item should contain a Checkbox node"
        );
    }
}

#[test]
fn test_callouts_and_details_and_footnotes() {
    let md = r#"
> [!NOTE]
> Callout body text here.

:::warning
Docusaurus warning text.
:::

<details open>
<summary>Expand me</summary>

Hidden details paragraph.[^1]

</details>

[^1]: Footnote explanation text.
"#;
    let nodes = convert_markdown_to_uinodes(md, "/docs");
    let note_callout = nodes
        .iter()
        .find(|n| n.class_selectors().iter().any(|c| c == "ae-callout-note"))
        .expect("Expected [!NOTE] callout");
    assert_eq!(note_callout.a11y_role(), "note");

    let warn_callout = nodes
        .iter()
        .find(|n| n.class_selectors().iter().any(|c| c == "ae-callout-warning"))
        .expect("Expected :::warning callout");
    assert_eq!(warn_callout.a11y_role(), "alert");

    let details = nodes
        .iter()
        .find(|n| n.semantic_tag() == SemanticTag::Details)
        .expect("Expected <details> node");
    assert!(details.details_open());

    let footnotes =
        nodes.iter().find(|n| n.id() == "footnotes").expect("Expected footnotes section");
    assert_eq!(footnotes.semantic_tag(), SemanticTag::Section);
}

#[test]
fn test_build_markdown_screen_pure_pb() {
    let md = r#"---
title: "Getting Started"
description: "How to use Aether"
tags: [beginner, tutorial]
---

# Getting Started
Welcome to the guide.

## Installation
Run `cargo install`.
"#;
    let (screen, title) = build_markdown_screen_pure_pb(
        md,
        Some("guide.md"),
        Some("/docs/guide"),
        None,
        "AetherUX",
        &[],
    );
    assert_eq!(title, "Getting Started");
    assert_eq!(screen.description(), "How to use Aether");
    assert!(screen.has_root());
    let root = screen.root();
    assert_eq!(root.id(), ID_ROOT);
    assert_eq!(root.r#type(), NodeType::Stack);

    let has_nav_bar = root.children().iter().any(|c| c.id() == "ae_doc_nav_bar");
    let has_drawer = root.children().iter().any(|c| c.id() == "ae_doc_drawer");
    let has_layout = root.children().iter().any(|c| c.id() == "ae_doc_layout");
    let has_modal = root.children().iter().any(|c| c.id() == "ae_search_modal");

    assert!(has_nav_bar, "Expected top navigation bar");
    assert!(has_drawer, "Expected responsive sidebar drawer");
    assert!(has_layout, "Expected 3-column layout shell");
    assert!(has_modal, "Expected ⌘K search modal dialog");
    assert!(screen.script_urls().is_empty(), "Pure PB screen should not inject legacy script URLs");
}

#[test]
fn test_search_repeater_reads_the_key_the_resource_writes() {
    fn find_repeater<'a>(
        root: layout_rust_proto::UINodeView<'a>,
    ) -> Option<layout_rust_proto::UINodeView<'a>> {
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            if node.has_repeater() {
                return Some(node);
            }
            for child in node.children().iter() {
                stack.push(child);
            }
        }
        None
    }

    let md = "---\ntitle: \"Guide\"\n---\n\n# Guide\n";
    let (screen, _) = build_markdown_screen_pure_pb(
        md,
        Some("guide.md"),
        Some("/docs/guide"),
        None,
        "AetherUX",
        &[],
    );

    let resource = screen
        .resources()
        .iter()
        .find(|r| r.id() == crate::doc_shell::SEARCH_INDEX_STATE_KEY)
        .expect("expected a Resource supplying the search index");

    assert!(
        resource.fetch_url().ends_with("/search_index.json"),
        "search index must be fetched as a standalone array, got {}",
        resource.fetch_url()
    );

    let repeater = find_repeater(screen.root()).expect("expected a search results repeater");
    assert_eq!(
        repeater.repeater().items_state_key(),
        resource.id(),
        "repeater must read the key the resource writes"
    );
}

#[test]
fn test_quickstart_md_end_to_end_to_html() {
    use protobuf::Serialize;

    let md = r#"---
title: "Quickstart"
layout: "default"
---

Get up and running with Aether in under five minutes. Learn how to verify your environment, scaffold a new project, run the development or production server, and preview live layouts on Android, iOS, and Web.

---

## Setup

### Prerequisites

Aether comes with a built-in diagnostic tool to verify all required compilers and runtimes on your machine:

```bash
# Clone repository
git clone https://github.com/aetherux/aether.git
cd aether

# Run toolchain diagnostics
make doctor
```

The doctor tool checks:
* **Python 3.9+** (Asset bundling & CLI tooling)
* **Rust & Cargo 1.75+** (Core transcoder, streaming layout engine, and server)
* **Node.js 18+ or `esbuild`** (TypeScript & Web runtime bundler)
* **Java 17+ JDK** (Kotlin compiler daemon & Android builds)

### Environment configuration

```bash
# Install local dependencies and configure wrappers
make setup
```

---

## Development server

Start the local server with hot reloading enabled:

```bash
cargo run --bin aether_server
```
"#;

    let (screen, title) = build_markdown_screen_pure_pb(
        md,
        Some("quickstart.md"),
        Some("/docs/quickstart"),
        None,
        "AetherUX",
        &[],
    );

    assert_eq!(title, "Quickstart");
    assert!(screen.has_root());

    let root = screen.root();
    assert_eq!(root.id(), ID_ROOT);
    assert_eq!(root.r#type(), NodeType::Stack);

    let pb_bytes = screen.serialize().expect("Protobuf serialization failed");
    assert!(!pb_bytes.is_empty());

    let registry = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();
    let artifacts = aether_web_ssr::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/docs/quickstart",
        "/_aether/styles.css",
        "global_hash",
        "{}",
        false,
        &registry,
    )
    .expect("Protocol web transcoder single pass failed");

    let html = &artifacts.shell_root_html;

    assert!(html.contains(CLASS_BUTTON), "HTML should contain standard .ae-button");
    assert!(html.contains(CLASS_BADGE), "HTML should contain standard .ae-badge");
    assert!(html.contains("ae-doc-code-block"), "HTML should contain .ae-doc-code-block");
    assert!(html.contains("ae-doc-search-card"), "HTML should contain .ae-doc-search-card");
    assert!(html.contains(CLASS_INPUT), "HTML should contain standard .ae-input");
    assert!(html.contains(CLASS_STACK), "HTML should contain standard .ae-stack");
    assert!(html.contains("Quickstart"), "HTML should contain page title");
    assert!(html.contains("Prerequisites"), "HTML should contain h3 Prerequisites");
    assert!(html.contains("git clone"), "HTML should contain bash code snippet");
    assert!(html.contains("Python 3.9+"), "HTML should contain strong inline text");
}

#[test]
fn test_immutable_sidebar_pregeneration_and_lfh_inlining() {
    let manifest = DocsManifest {
        version: "1.0".to_string(),
        app_name: "AetherUX".to_string(),
        mount_route: "/docs".to_string(),
        title: "AetherUX Documentation".to_string(),
        home_route: "/".to_string(),
        product_name: "AetherUX".to_string(),
        docs_label: "Docs".to_string(),
        exit_label: "Back to App".to_string(),
        categories: vec![
            crate::DocCategoryManifest {
                category: "Getting Started".to_string(),
                items: vec![
                    crate::DocItemManifest {
                        file: "overview.md".to_string(),
                        slug: "overview".to_string(),
                        route: "/docs/overview".to_string(),
                        title: "Overview".to_string(),
                        description: "Intro overview".to_string(),
                        tags: vec![],
                        headings: vec![],
                    },
                    crate::DocItemManifest {
                        file: "quickstart.md".to_string(),
                        slug: "quickstart".to_string(),
                        route: "/docs/quickstart".to_string(),
                        title: "Quickstart".to_string(),
                        description: "Quick start guide".to_string(),
                        tags: vec![],
                        headings: vec![],
                    },
                ],
            },
            crate::DocCategoryManifest {
                category: "Core Architecture".to_string(),
                items: vec![crate::DocItemManifest {
                    file: "architecture.md".to_string(),
                    slug: "architecture".to_string(),
                    route: "/docs/architecture".to_string(),
                    title: "Architecture".to_string(),
                    description: "Architecture breakdown".to_string(),
                    tags: vec![],
                    headings: vec![],
                }],
            },
        ],
        search_index: vec![],
        ..Default::default()
    };

    let sidebar = crate::doc_shell::build_immutable_doc_sidebar(
        Some(&manifest),
        &[],
        "/",
        "Back to App",
        "/docs",
    );

    assert!(!sidebar.desktop_lfh.is_empty(), "Sidebar must have non-empty desktop LFH");
    assert!(!sidebar.mobile_lfh.is_empty(), "Sidebar must have non-empty mobile LFH");
    assert!(!sidebar.desktop_pb_bytes.is_empty(), "Sidebar must serialize desktop Protobuf bytes");
    assert_eq!(sidebar.flat_items.len(), 3, "Flat items should contain 3 entries");

    let (screen1, _) = build_markdown_screen_pure_pb_with_sidebar(
        "# Overview\nWelcome to Aether.",
        Some("overview.md"),
        Some("/docs/overview"),
        Some(&sidebar),
        Some(&manifest),
        "AetherUX",
        &[],
    );

    let (screen2, _) = build_markdown_screen_pure_pb_with_sidebar(
        "# Architecture\nDeep dive into internals.",
        Some("architecture.md"),
        Some("/docs/architecture"),
        Some(&sidebar),
        Some(&manifest),
        "AetherUX",
        &[],
    );

    let root1 = screen1.root();
    let root2 = screen2.root();

    let drawer1 = root1.children().iter().find(|c| c.id() == "ae_doc_drawer").expect("Drawer 1");
    let drawer2 = root2.children().iter().find(|c| c.id() == "ae_doc_drawer").expect("Drawer 2");

    let lfh_d1 = if !drawer1.lfh().is_empty() {
        Some(drawer1.lfh().to_str().unwrap().to_string())
    } else {
        None
    };
    let lfh_d2 = if !drawer2.lfh().is_empty() {
        Some(drawer2.lfh().to_str().unwrap().to_string())
    } else {
        None
    };

    assert_eq!(lfh_d1, lfh_d2, "Drawer LFH must be identical across pages for subtree cache hits");
    assert_eq!(lfh_d1, Some(sidebar.mobile_lfh.clone()));
}

#[test]
fn test_markdown_dangerous_link_sanitization() {
    assert_eq!(resolve_canonical_url("javascript:alert(1)", "/docs"), "#");
    assert_eq!(resolve_canonical_url("data:text/html,<script>evil()</script>", "/docs"), "#");
    assert_eq!(resolve_canonical_url("vbscript:msgbox(1)", "/docs"), "#");
    assert_eq!(resolve_canonical_url("https://example.com", "/docs"), "https://example.com");
    assert_eq!(resolve_canonical_url("./guide.md", "/docs/"), "/docs/guide");
}

#[test]
fn test_markdown_diagnostics_ae3001_and_ae3002() {
    // 1. AE3001 - Frontmatter syntax error (missing colon)
    let md_bad_fm = r#"---
title: "Guide"
invalid_yaml_line_without_colon
---
# Content
"#;
    let mut sink1 = DiagnosticSink::new();
    let _ = extract_frontmatter_with_sink(md_bad_fm, "bad_fm.md", &mut sink1);
    assert!(sink1.has_fatal);
    assert!(sink1.diagnostics.iter().any(|d| d.code == "AE3001"));

    // 2. AE3001 - Unclosed frontmatter
    let md_unclosed = r#"---
title: "Unclosed"
# Just text
"#;
    let mut sink2 = DiagnosticSink::new();
    let _ = extract_frontmatter_with_sink(md_unclosed, "unclosed.md", &mut sink2);
    assert!(sink2.has_fatal);
    assert!(sink2.diagnostics.iter().any(|d| d.code == "AE3001"));

    // 3. AE3002 - Invalid Mermaid diagram syntax
    let md_bad_mermaid = r#"
```mermaid
invalidDiagramHeader
  A --> B
```
"#;
    let mut sink3 = DiagnosticSink::new();
    let nodes = convert_markdown_to_uinodes_with_sink(
        md_bad_mermaid,
        "/docs/mermaid",
        "mermaid.md",
        &mut sink3,
    );
    assert!(!nodes.is_empty());
    assert!(sink3.diagnostics.iter().any(|d| d.code == "AE3002"));
}

#[test]
fn test_pure_tab_group_node_reactive_bindings_and_zero_passthrough() {
    let tabs = vec![
        (
            "JSX".to_string(),
            "jsx".to_string(),
            "export default () => <div>Hello</div>;".to_string(),
        ),
        (
            "Kotlin".to_string(),
            "kotlin".to_string(),
            "fun main() { println(\"Hello\") }".to_string(),
        ),
    ];
    let card = create_pure_tab_group_node(&tabs, 0);

    assert!(card.class_selectors().iter().any(|c| c == CLASS_DOC_TABS));
    assert!(card.html_passthrough().is_empty(), "Tab group root must not use html_passthrough");
    assert!(!card.layout_style().has_padding(), "Tab group card must not apply outer padding");

    // Children: [header, panel_0, panel_1]
    assert_eq!(card.children().len(), 3);
    let header = card.children().get(0).unwrap();
    assert!(header.class_selectors().iter().any(|c| c == "ae-doc-code-header"));
    let panel_0 = card.children().get(1).unwrap();
    let panel_1 = card.children().get(2).unwrap();

    let tab_list = header.children().get(0).unwrap();
    assert!(tab_list.class_selectors().iter().any(|c| c == CLASS_SEGMENT));
    let btn_0 = tab_list.children().get(0).unwrap();
    let btn_1 = tab_list.children().get(1).unwrap();

    assert!(btn_0.html_passthrough().is_empty());
    assert!(btn_1.html_passthrough().is_empty());

    // Verify typed SetState command on tab buttons writes persistent storage.ae_doc_dialect
    let cmd_0 = btn_0.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_0.r#type(), CommandType::SetState);
    assert_eq!(cmd_0.set_state_params().key(), "storage.ae_doc_dialect");
    assert_eq!(cmd_0.set_state_params().value().string_value(), "JSX");

    let cmd_1 = btn_1.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_1.r#type(), CommandType::SetState);
    assert_eq!(cmd_1.set_state_params().key(), "storage.ae_doc_dialect");
    assert_eq!(cmd_1.set_state_params().value().string_value(), "Kotlin");

    // Selection must be bound to keys the runtimes read. `variant` is not
    // one of them -- only the Button component reads `variant`, and only
    // statically -- so binding it left the tab strip inert on mobile.
    for btn in [&btn_0, &btn_1] {
        assert!(
            btn.style_overrides()
                .iter()
                .any(|o| o.field() == layout_rust_proto::StyleField::Background),
            "tab button needs a reactive background"
        );
        assert!(
            btn.style_overrides()
                .iter()
                .any(|o| o.field() == layout_rust_proto::StyleField::BorderColor),
            "tab button needs a reactive border color"
        );
        assert!(
            btn.style_overrides()
                .iter()
                .any(|o| o.field() == layout_rust_proto::StyleField::Opacity),
            "tab button needs a reactive opacity"
        );
        assert!(
            !btn.state_bindings()
                .iter()
                .any(|b| b.field() == layout_rust_proto::BindingField::Variant
                    || b.key() == "variant"),
            "tab button uses StyleOverride rather than a variant binding"
        );
    }

    // Verify reactive conditional_render binding on panels and Studio-style copy icon buttons in
    // header
    assert!(panel_0.html_passthrough().is_empty());
    assert!(panel_1.html_passthrough().is_empty());
    assert!(panel_0
        .state_bindings()
        .iter()
        .any(|b| b.field() == layout_rust_proto::BindingField::ConditionalRender));
    assert!(panel_1
        .state_bindings()
        .iter()
        .any(|b| b.field() == layout_rust_proto::BindingField::ConditionalRender));

    // Each panel contains the `<pre class="ae-doc-pre language-...">` directly without a redundant
    // inner language chip toolbar
    assert_eq!(panel_0.children().len(), 1);
    let pre_0 = panel_0.children().get(0).unwrap();
    assert_eq!(pre_0.semantic_tag(), SemanticTag::Pre);
    assert!(pre_0.class_selectors().iter().any(|c| c == "ae-doc-pre"));
    assert_eq!(pre_0.layout_style().text_style().font_size().dp(), 13.0);
    assert_eq!(pre_0.layout_style().text_style().line_height().dp(), 20.0);
    assert_eq!(pre_0.layout_style().padding().top().dp(), 12.0);
    assert_eq!(pre_0.layout_style().padding().left().dp(), 16.0);
    assert_eq!(pre_0.layout_style().padding().right().dp(), 16.0);
    assert!(!pre_0.layout_style().has_radius());

    // Header children: [tab_list, copy_btn_0, copy_btn_1]
    assert_eq!(header.children().len(), 3);
    let copy_btn_0 = header.children().get(1).unwrap();
    assert!(copy_btn_0.class_selectors().iter().any(|c| c == "ae-doc-copy-btn"));
    assert!(copy_btn_0
        .state_bindings()
        .iter()
        .any(|b| b.field() == layout_rust_proto::BindingField::ConditionalRender));
    assert_eq!(copy_btn_0.children().len(), 2, "copy button should have copy + check SVG icons");
    assert_eq!(copy_btn_0.children().get(0).unwrap().r#type(), NodeType::Svg);
    assert_eq!(copy_btn_0.children().get(1).unwrap().r#type(), NodeType::Svg);

    let copy_cmds = copy_btn_0.actions().get(0).unwrap().commands();
    assert_eq!(copy_cmds.len(), 3);
    let copy_cmd = copy_cmds.get(0).unwrap();
    assert_eq!(copy_cmd.r#type(), CommandType::Clipboard);
    assert_eq!(copy_cmd.clipboard_params().text(), "export default () => <div>Hello</div>;");
    let set_cmd = copy_cmds.get(1).unwrap();
    assert_eq!(set_cmd.r#type(), CommandType::SetState);
    assert_eq!(set_cmd.set_state_params().key(), "copy_tab_0_0");
    assert_eq!(set_cmd.set_state_params().value().string_value(), "true");
    let delayed_cmd = copy_cmds.get(2).unwrap();
    assert_eq!(delayed_cmd.r#type(), CommandType::Delayed);
    assert_eq!(delayed_cmd.delayed_command_params().delay_ms(), 3000);
    assert_eq!(delayed_cmd.delayed_command_params().command().r#type(), CommandType::SetState);
    assert_eq!(
        delayed_cmd.delayed_command_params().command().set_state_params().key(),
        "copy_tab_0_0"
    );
    assert_eq!(
        delayed_cmd.delayed_command_params().command().set_state_params().value().string_value(),
        "false"
    );
}

#[test]
fn test_lists_and_task_list_lowering() {
    let md = r#"
1. First ordered item
2. Second ordered item

- [x] Completed task
- [ ] Pending task
"#;
    let nodes = convert_markdown_to_uinodes(md, "/docs/lists");
    assert_eq!(nodes.len(), 2);

    // 1. Ordered list
    let ol = &nodes[0];
    assert_eq!(ol.r#type(), NodeType::Stack);
    assert_eq!(ol.semantic_tag(), SemanticTag::Ol);
    assert_eq!(ol.layout_style().direction(), layout_rust_proto::StackDirection::Vertical);
    assert_eq!(ol.list_marker().style(), ListMarkerStyle::Decimal);
    assert_eq!(ol.list_marker().start(), 1);
    assert_eq!(ol.children().len(), 2);
    assert_ne!(
        ol.children().get(0).unwrap().id(),
        ol.children().get(1).unwrap().id(),
        "List items must have unique node IDs"
    );

    // 2. Task list (unordered list with Checkbox children)
    let ul = &nodes[1];
    assert_eq!(ul.r#type(), NodeType::Stack);
    assert_eq!(ul.semantic_tag(), SemanticTag::Ul);
    assert_eq!(ul.list_marker().style(), ListMarkerStyle::Disc);
    let li_checked = ul.children().get(0).unwrap();
    let cb_checked = li_checked
        .children()
        .iter()
        .find(|c| c.r#type() == NodeType::Checkbox)
        .expect("Expected NodeType::Checkbox in task list item");
    assert!(cb_checked.checked());
    assert!(cb_checked.a11y_checked());
    assert!(cb_checked.disabled());
    assert!(cb_checked.read_only());

    let li_unchecked = ul.children().get(1).unwrap();
    let cb_unchecked = li_unchecked
        .children()
        .iter()
        .find(|c| c.r#type() == NodeType::Checkbox)
        .expect("Expected NodeType::Checkbox in second task list item");
    assert!(!cb_unchecked.checked());
}

#[test]
fn test_table_cross_platform_layout_and_alignment() {
    let md = r#"
| Left Col | Center Col | Right Col |
| :--- | :---: | ---: |
| A1 | B1 | C1 |
| A2 | B2 | C2 |
"#;
    let nodes = convert_markdown_to_uinodes(md, "/docs/tables");
    assert_eq!(nodes.len(), 1);
    let table = &nodes[0];
    assert_eq!(table.r#type(), NodeType::Stack);
    assert_eq!(table.semantic_tag(), SemanticTag::Table);
    assert_eq!(table.layout_style().direction(), layout_rust_proto::StackDirection::Vertical);

    // Children: [thead, tbody]
    assert_eq!(table.children().len(), 2);
    let thead = table.children().get(0).unwrap();
    let tbody = table.children().get(1).unwrap();
    assert_eq!(thead.semantic_tag(), SemanticTag::Thead);
    assert_eq!(tbody.semantic_tag(), SemanticTag::Tbody);

    let header_row = thead.children().get(0).unwrap();
    assert_eq!(header_row.semantic_tag(), SemanticTag::Tr);
    assert_eq!(
        header_row.layout_style().direction(),
        layout_rust_proto::StackDirection::Horizontal
    );
    assert_eq!(header_row.children().len(), 3);

    let th_0 = header_row.children().get(0).unwrap();
    let th_1 = header_row.children().get(1).unwrap();
    let th_2 = header_row.children().get(2).unwrap();
    assert_eq!(th_0.r#type(), NodeType::Text);
    assert_eq!(th_0.text_value(), "Left Col");
    assert_eq!(th_1.text_value(), "Center Col");
    assert_eq!(th_2.text_value(), "Right Col");
    assert_eq!(th_0.semantic_tag(), SemanticTag::Th);
    assert_eq!(th_0.table_cell().scope(), TableHeaderScope::Col);
    assert_eq!(th_0.layout_style().flex_grow(), 1.0);
    assert_eq!(
        th_0.layout_style().text_style().text_align(),
        layout_rust_proto::CssTextAlign::Left
    );
    assert_eq!(
        th_1.layout_style().text_style().text_align(),
        layout_rust_proto::CssTextAlign::Center
    );
    assert_eq!(
        th_2.layout_style().text_style().text_align(),
        layout_rust_proto::CssTextAlign::Right
    );
}

#[test]
fn test_image_alt_capture_and_lazy_loading() {
    let md = r#"Here is an image: ![Architecture Diagram](/assets/arch.png "System Arch") in a paragraph."#;
    let nodes = convert_markdown_to_uinodes(md, "/docs/images");
    assert_eq!(nodes.len(), 1);
    let p = &nodes[0];
    let img = p
        .children()
        .iter()
        .find(|c| c.r#type() == NodeType::Image)
        .expect("Expected NodeType::Image child");
    assert_eq!(img.url(), "/assets/arch.png");
    assert_eq!(img.image_alt(), "Architecture Diagram");
    assert_eq!(img.node_title(), "System Arch");
    assert_eq!(img.loading_strategy(), LoadingStrategy::Lazy);

    // Verify alt text did not leak into sibling text nodes
    for child in p.children().iter() {
        if child.r#type() != NodeType::Image {
            assert!(
                !child.text_value().to_str().unwrap_or("").contains("Architecture Diagram"),
                "Image alt text must not leak into surrounding paragraph text"
            );
        }
    }
}

#[test]
fn test_callouts_github_and_docusaurus_admonitions() {
    let md = r#"
> [!NOTE]
> Always use pure Protobuf nodes.

:::warning
Avoid untyped HTML passthrough attributes.
:::
"#;
    let nodes = convert_markdown_to_uinodes(md, "/docs/callouts");
    assert_eq!(nodes.len(), 2);

    let note_callout = &nodes[0];
    assert_eq!(note_callout.r#type(), NodeType::Stack);
    assert_eq!(note_callout.a11y_role(), "note");
    assert!(note_callout.class_selectors().iter().any(|c| c == "ae-callout-note"));

    let warn_callout = &nodes[1];
    assert_eq!(warn_callout.r#type(), NodeType::Stack);
    assert_eq!(warn_callout.a11y_role(), "alert");
    assert!(warn_callout.class_selectors().iter().any(|c| c == "ae-callout-warning"));
}

#[test]
fn test_details_summary_and_footnotes() {
    let md = r#"
Here is a statement with a footnote[^1].

<details open>
<summary>Advanced Configuration</summary>

Hidden details body content.
</details>

[^1]: Footnote explanation text.
"#;
    let nodes = convert_markdown_to_uinodes(md, "/docs/advanced");
    // Expect paragraph, details card, and footnotes section
    assert!(nodes.iter().any(|n| n.id() == "footnotes"));
    let details = nodes
        .iter()
        .find(|n| n.semantic_tag() == SemanticTag::Details)
        .expect("Expected collapsible details card");
    assert!(details.details_open());
    let summary_node = details.children().get(0).unwrap();
    assert_eq!(summary_node.semantic_tag(), SemanticTag::Summary);
    assert_eq!(summary_node.text_value().to_str().unwrap_or(""), "Advanced Configuration");
}

#[test]
fn test_heading_slug_deduplication_custom_ids_and_toc_scroll_commands() {
    let md = r#"
## Setup
First setup section.

## Setup
Second setup section with duplicate title.

### Custom Anchor {#my-custom-anchor}
"#;
    let (meta, _) = extract_markdown_metadata(md);
    let headings = meta.headings;
    let nodes = convert_markdown_to_uinodes(md, "/docs/headings");
    assert_eq!(headings.len(), 3);
    assert_eq!(headings[0].id, "setup");
    assert_eq!(headings[1].id, "setup-1");
    assert_eq!(headings[2].id, "my-custom-anchor");

    // Verify H2/H3 node IDs match deduplicated/custom slugs
    assert!(nodes.iter().any(|n| n.id() == "setup"));
    assert!(nodes.iter().any(|n| n.id() == "setup-1"));
    assert!(nodes.iter().any(|n| n.id() == "my-custom-anchor"));

    // Verify TOC uses ScrollIntoView and ScrollNode commands
    let (_, Some(desktop_toc)) = crate::doc_shell::build_doc_toc(&headings) else {
        panic!("Expected non-empty desktop TOC");
    };
    let toc_list = desktop_toc.children().get(1).unwrap();
    let first_toc_btn = toc_list.children().get(0).unwrap();
    let scroll_cmd = first_toc_btn.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(scroll_cmd.r#type(), CommandType::ScrollIntoView);
    assert_eq!(scroll_cmd.scroll_into_view_params().target_node_id(), "setup");
    assert!(scroll_cmd.scroll_into_view_params().animated());

    let back_to_top_btn = desktop_toc.children().get(2).unwrap();
    let top_cmd = back_to_top_btn.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(top_cmd.r#type(), CommandType::ScrollNode);
    assert_eq!(top_cmd.scroll_node_params().y(), 0.0);
}

#[test]
fn test_zero_html_passthrough_and_zero_html_source_across_kitchen_sink_screen() {
    let md = r#"---
title: "Kitchen Sink Conformance"
description: "Verifies zero html_passthrough and zero html_source across all Markdown features"
# YAML comment inside frontmatter
category: "Architecture --- Core"
---

# Kitchen Sink Conformance {#top-title}

> [!IMPORTANT]
> Cross-platform conformance check.

=== "JSX"
```jsx
export default () => <Text>Hi</Text>;
```

=== "Kotlin"
```kotlin
@Composable fun Hi() {}
```

```mermaid
flowchart LR
  A["Markdown AST"] --> B("Typed UINode")
```

| Feature | Status |
| :--- | :---: |
| Pure Protobuf | Ready |

- [x] Zero `html_passthrough`
- [x] Zero `html_source`
"#;
    let (screen, title) = build_markdown_screen_pure_pb(
        md,
        Some("kitchen_sink.md"),
        Some("/docs/kitchen-sink"),
        None,
        "AetherUX",
        &[],
    );
    assert_eq!(title, "Kitchen Sink Conformance");
    assert_eq!(
        screen.description(),
        "Verifies zero html_passthrough and zero html_source across all Markdown features"
    );
    assert!(
        screen.initial_state().contains_key("storage.ae_doc_dialect"),
        "UIScreen.initial_state must initialize storage.ae_doc_dialect"
    );

    fn assert_pure_node(node: layout_rust_proto::UINodeView<'_>) {
        assert!(
            node.html_passthrough().is_empty(),
            "Node '{}' has forbidden html_passthrough keys",
            node.id()
        );
        assert!(node.html_source().is_empty(), "Node '{}' has forbidden html_source", node.id());
        assert!(
            node.layout_style().css_passthrough().is_empty(),
            "Node '{}' has forbidden css_passthrough",
            node.id()
        );
        // Scripts are permitted, but only as cross-platform state/navigation
        // expressions. Anything reaching for the DOM is web-only by
        // construction and silently does nothing on Android and iOS.
        const DOM_APIS: &[&str] = &[
            "document.",
            "window.",
            "getElementById",
            "querySelector",
            "classList",
            "innerHTML",
            "addEventListener",
        ];
        for action in node.actions().iter() {
            let script = action.script_payload();
            for api in DOM_APIS {
                assert!(
                    !script.contains(api),
                    "Node '{}' has a script touching the DOM ('{}'), which is inert on mobile: {}",
                    node.id(),
                    api,
                    script
                );
            }
        }
        for child in node.children().iter() {
            assert_pure_node(child);
        }
    }

    assert_pure_node(screen.root());
}

#[test]
fn test_desktop_only_chrome_is_hidden_by_default_for_mobile() {
    // There is no working cross-platform responsive mechanism yet, so the
    // shell emits both navigations and the default must be the mobile one.
    // Without `hidden`, Android and iOS render the desktop sidebar *and*
    // the drawer, and the desktop TOC rail *and* the accordion.
    let headings = vec![
        HeadingInfo { level: 2, id: "alpha".to_string(), text: "Alpha".to_string() },
        HeadingInfo { level: 3, id: "beta".to_string(), text: "Beta".to_string() },
    ];
    let (mobile_accordion, desktop_toc) = crate::doc_shell::build_doc_toc(&headings);

    let desktop_toc = desktop_toc.expect("Expected a desktop TOC rail");
    assert!(
        desktop_toc.hidden(),
        "Desktop TOC rail must default to hidden so mobile shows only the accordion"
    );

    let mobile_accordion = mobile_accordion.expect("Expected a mobile TOC accordion");
    assert!(
        !mobile_accordion.hidden(),
        "The mobile accordion is the cross-platform default and must stay visible"
    );
}

/// Every `UINode` id reachable from `root`, in depth-first order.
fn collect_ids(node: layout_rust_proto::UINodeView<'_>, out: &mut Vec<String>) {
    if !node.id().is_empty() {
        out.push(node.id().to_string());
    }
    for child in node.children().iter() {
        collect_ids(child, out);
    }
}

#[test]
fn test_headings_lower_inline_formatting_into_children() {
    // A heading used to be a leaf whose `text_value` was the concatenated
    // plain text, so `<code>`, `<strong>` and links inside it were erased.
    let md = "## Call `build()` for **fast** [docs](/docs/guide)\n";
    let nodes = convert_markdown_to_uinodes(md, "/docs");
    let h2 =
        nodes.iter().find(|n| n.semantic_tag() == SemanticTag::H2).expect("Expected an H2 node");

    let tags: Vec<SemanticTag> = h2.children().iter().map(|c| c.semantic_tag()).collect();
    assert!(
        tags.contains(&SemanticTag::Code),
        "Inline code in a heading must survive as a Code span, got {tags:?}"
    );
    assert!(
        tags.contains(&SemanticTag::Strong),
        "Bold in a heading must survive as a Strong span, got {tags:?}"
    );

    let link = h2
        .children()
        .iter()
        .find(|c| c.semantic_tag() == SemanticTag::A)
        .expect("A link in a heading must survive as an anchor node");
    assert_eq!(link.url(), "/docs/guide");
    assert!(
        !link.actions().is_empty(),
        "An in-app link keeps its Navigate action even inside a heading"
    );

    // The flattened form must be gone: text lives in the children now.
    assert!(
        h2.text_value().is_empty() || h2.children().is_empty(),
        "A heading must not carry both a text_value and inline children"
    );
}

#[test]
fn test_heading_anchor_uses_the_full_inline_text() {
    // The slug is derived from the plain-text projection, which must still
    // include the text of the formatted runs now that they are children.
    let md = "## Call `build()` for **fast** docs\n";
    let (meta, _) = extract_markdown_metadata(md);
    assert_eq!(meta.headings.len(), 1);
    assert_eq!(meta.headings[0].text, "Call \u{2066}build()\u{2069} for fast docs");
    assert_eq!(meta.headings[0].id, "call-build-for-fast-docs");

    let nodes = convert_markdown_to_uinodes(md, "/docs");
    let h2 = nodes.iter().find(|n| n.semantic_tag() == SemanticTag::H2).unwrap();
    assert_eq!(h2.id(), "call-build-for-fast-docs");
}

#[test]
fn test_code_in_plain_text_headings_and_snippets_is_isolated_left_to_right() {
    // The table of contents and the search results show headings and section
    // snippets as plain text, with no `<code>` element for the stylesheet to
    // isolate. On a right-to-left page the bidi algorithm reordered the
    // punctuation of the code (`"scripting": "disabled"` rendered as
    // `":"scripting disabled""`), so code spans carry LRI ... PDI there.
    let md = "# \u{627}\u{644}\u{62a}\u{648}\u{62c}\u{64a}\u{647} `<Router>`\n\n\
              ## \u{627}\u{644}\u{625}\u{635}\u{62f}\u{627}\u{631}\u{627}\u{62a} (`\"scripting\": \"disabled\"`)\n\n\
              \u{627}\u{633}\u{62a}\u{62e}\u{62f}\u{645} `<Router initialPath=\"/home\">` \u{647}\u{646}\u{627}.\n";
    let (meta, _) = extract_markdown_metadata(md);
    assert_eq!(meta.headings.len(), 1);
    let heading = &meta.headings[0];
    assert!(
        heading.text.ends_with("(\u{2066}\"scripting\": \"disabled\"\u{2069})"),
        "TOC text must isolate the code span, got {:?}",
        heading.text
    );
    // The anchor and the page title are unchanged by the isolates.
    let releases = "\u{627}\u{644}\u{625}\u{635}\u{62f}\u{627}\u{631}\u{627}\u{62a}";
    assert_eq!(heading.id, slugify(&format!("{releases} scripting disabled")));
    assert!(!meta.title.contains(['\u{2066}', '\u{2069}']), "title: {:?}", meta.title);
    let (snippet, keywords) = &meta.section_snippets[0];
    assert!(
        snippet.contains("\u{2066}<Router initialPath=\"/home\">\u{2069}"),
        "search snippet must isolate the code span, got {snippet:?}"
    );
    assert!(!keywords.contains(['\u{2066}', '\u{2069}']), "keywords: {keywords:?}");

    // The rendered TOC (built from the lowering walk) shows the same text.
    let mut lowered = DocMetadata::default();
    convert_markdown_to_uinodes_single_pass(md, "/docs", &mut lowered);
    assert_eq!(lowered.headings[0].text, heading.text);
    assert_eq!(lowered.title, meta.title);

    // Search matching runs on keywords, which must stay free of isolates.
    let mut index = Vec::new();
    push_search_rows(&mut index, &meta, "/ar/docs/x", "Docs");
    assert!(index.iter().all(|row| !row.keywords.contains(['\u{2066}', '\u{2069}'])));
    assert!(index.iter().any(|row| row.display_title.contains("\u{2066}\"scripting\"")));
}

#[test]
fn test_line_ending_in_code_keeps_the_break_space_outside_the_code() {
    // A soft break used to append its space to whatever span came last, so a
    // line ending in `code` put the space inside the code's box.
    let md = "Use `<Router initialPath=\"/home\">`\nwith routes, and **bold**\ntext.\n";
    let nodes = convert_markdown_to_uinodes(md, "/docs");
    let p = nodes.iter().find(|n| n.semantic_tag() == SemanticTag::P).expect("paragraph");
    let kids: Vec<(SemanticTag, String)> = p
        .children()
        .iter()
        .map(|c| (c.semantic_tag(), c.text_value().to_str().unwrap_or("").to_string()))
        .collect();
    let code = kids.iter().position(|(t, _)| *t == SemanticTag::Code).expect("code span");
    assert_eq!(kids[code].1, "<Router initialPath=\"/home\">", "children: {kids:?}");
    assert!(kids[code + 1].1.starts_with(' '), "children: {kids:?}");
    let all: String = kids.iter().map(|(_, t)| t.as_str()).collect();
    assert_eq!(all, "Use <Router initialPath=\"/home\"> with routes, and bold text.");
}

#[test]
fn test_search_snippet_cut_inside_code_closes_the_isolate() {
    let long = format!("{}\u{2066}{}\u{2069}", "word ".repeat(4), "x".repeat(200));
    let cut = truncate_search_snippet(&long, 120);
    assert!(cut.ends_with("\u{2069}…"), "got {cut:?}");
}

#[test]
fn test_metadata_anchors_match_rendered_heading_anchors() {
    // The invariant behind collapsing the two parses: the ids the table of
    // contents and the search index link to are exactly the ids the
    // rendered headings carry. The document below is built from the cases
    // that used to diverge -- duplicate titles, an explicit id, a task
    // list and a tab block the metadata parser could not see.
    let md = r#"# Title

## Setup
Text.

=== "Rust"

```rust
let x = 1;
```

=== "Go"

```go
x := 1
```

## Setup
Duplicate.

### Custom {#pinned}

- [x] A task list the old metadata parser lowered as literal text
- [ ] Second item

## `code` and **bold** in a heading
"#;
    let (meta, _) = extract_markdown_metadata(md);
    let nodes = convert_markdown_to_uinodes(md, "/docs");

    let rendered: Vec<String> = nodes
        .iter()
        .filter(|n| matches!(n.semantic_tag(), SemanticTag::H2 | SemanticTag::H3))
        .map(|n| n.id().to_string())
        .collect();
    let advertised: Vec<String> = meta.headings.iter().map(|h| h.id.clone()).collect();

    assert_eq!(
        advertised, rendered,
        "Every TOC anchor must name a heading that actually carries that id"
    );
    assert_eq!(advertised, vec!["setup", "setup-1", "pinned", "code-and-bold-in-a-heading"]);
}

#[test]
fn test_search_text_includes_tab_panel_content() {
    // Tab bodies are hidden behind a sentinel during parsing. They are
    // still page content, so a reader searching for a snippet that only
    // appears under one tab has to be able to find the page.
    let md = r#"# Guide

=== "Rust"

```rust
let needle = 1;
```

=== "Go"

```go
needle := 1
```
"#;
    let (meta, _) = extract_markdown_metadata(md);
    assert!(
        meta.body_text.contains("needle"),
        "Tab panel content must reach the search index, got: {}",
        meta.body_text
    );
    assert!(
        !meta.body_text.contains(TAB_GROUP_SENTINEL_PREFIX),
        "The synthetic sentinel must never be indexed, got: {}",
        meta.body_text
    );
}

#[test]
fn test_the_two_legacy_screen_builders_agree_byte_for_byte() {
    // Both public entry points are now shims over one core, so the only
    // way they can differ is if someone reintroduces a second copy.
    use protobuf::Serialize;

    let md = "# Title\n\n## Section\n\nBody with a [link](/docs/other).\n";
    let (plain, plain_title) =
        build_markdown_screen_pure_pb(md, Some("guide.md"), Some("/docs/guide"), None, "App", &[]);

    let mut sink = DiagnosticSink::new();
    let (with_sink, sink_title) = build_markdown_screen_pure_pb_with_sink(
        md,
        Some("guide.md"),
        Some("/docs/guide"),
        None,
        "App",
        &[],
        &mut sink,
    );

    assert_eq!(plain_title, sink_title);
    assert_eq!(
        plain.serialize().unwrap().to_vec(),
        with_sink.serialize().unwrap().to_vec(),
        "Asking for diagnostics must not change the compiled screen"
    );
}

#[test]
fn test_a_diagnostic_sink_no_longer_costs_you_the_sidebar() {
    // The old sink-taking builder had its own copy of the body with
    // `sidebar: None` baked in, so a caller that wanted diagnostics
    // silently lost the prebuilt navigation -- and with it the prev/next
    // footer, which is derived from the sidebar's flat item list.
    let sidebar = crate::doc_shell::ImmutableDocSidebar {
        flat_items: vec![
            (
                "Guides".to_string(),
                "intro.md".to_string(),
                "/docs/intro".to_string(),
                "Introduction".to_string(),
            ),
            (
                "Guides".to_string(),
                "guide.md".to_string(),
                "/docs/guide".to_string(),
                "The Guide".to_string(),
            ),
            (
                "Guides".to_string(),
                "next.md".to_string(),
                "/docs/next".to_string(),
                "What Next".to_string(),
            ),
        ],
        ..Default::default()
    };

    let md = "# The Guide\n\nBody.\n";
    let mut sink = DiagnosticSink::new();
    let (screen, _) = build_markdown_screen(
        md,
        ScreenBuildOptions {
            current_file: Some("guide.md"),
            current_route: Some("/docs/guide"),
            sidebar: Some(&sidebar),
            app_name: "App",
            ..Default::default()
        },
        &mut sink,
    );

    let mut ids = Vec::new();
    collect_ids(screen.root(), &mut ids);
    let footer: Vec<&String> = ids.iter().filter(|id| id.starts_with("ae_doc_nav_")).collect();
    assert!(
        !footer.is_empty(),
        "A sidebar passed alongside a sink must still drive the prev/next footer; ids: {ids:?}"
    );
}

#[test]
fn test_a_footnotes_heading_does_not_collide_with_the_footnote_section() {
    // Found by the fuzz harness. The generated footnote section used to
    // hardcode `id = "footnotes"`, which is also what `## Footnotes`
    // slugs to -- so a document that both cites a footnote and has a
    // heading by that name emitted two nodes with the same anchor, and
    // the table of contents' `#footnotes` link resolved to whichever the
    // runtime's tree walk happened to reach first.
    let md = "# Title\n\n## Footnotes\n\nSee the note.[^1]\n\n[^1]: The note.\n";
    let nodes = convert_markdown_to_uinodes(md, "/docs");

    let mut ids = Vec::new();
    for node in &nodes {
        collect_ids(node.as_view(), &mut ids);
    }
    let mut seen = std::collections::HashSet::new();
    let duplicates: Vec<&String> =
        ids.iter().filter(|id| !id.is_empty() && !seen.insert((*id).clone())).collect();
    assert!(duplicates.is_empty(), "Anchors must be unique within a document; got {duplicates:?}");

    // The heading keeps the unsuffixed anchor: it is the one an author
    // would have linked to.
    assert!(ids.contains(&"footnotes".to_string()), "ids: {ids:?}");
    assert!(ids.contains(&"footnotes-1".to_string()), "ids: {ids:?}");
}

// ==================================================================
// Round 8: fence metadata, callout ordering, depth guard, state seed
// ==================================================================

/// Walks a subtree and returns every node satisfying `pred`.
fn collect(
    node: layout_rust_proto::UINodeView<'_>,
    out: &mut Vec<UINode>,
    pred: &dyn Fn(&UINode) -> bool,
) {
    let owned = node.to_owned();
    if pred(&owned) {
        out.push(owned);
    }
    for child in node.children().iter() {
        collect(child, out, pred);
    }
}

fn find_all(nodes: &[UINode], pred: impl Fn(&UINode) -> bool) -> Vec<UINode> {
    let mut out = Vec::new();
    for n in nodes {
        collect(n.as_view(), &mut out, &pred);
    }
    out
}

#[test]
fn test_fence_info_parses_language_title_gutter_and_highlight_ranges() {
    let f = FenceInfo::parse(r#"rust title="src/main.rs" showLineNumbers {2,4-6}"#);
    assert_eq!(f.lang, "rust");
    assert_eq!(f.title.as_deref(), Some("src/main.rs"));
    assert!(f.show_line_numbers);
    assert_eq!(f.highlight_lines, vec![2, 4, 5, 6]);

    // A bare language is still the overwhelmingly common case.
    let plain = FenceInfo::parse("python");
    assert_eq!(plain.lang, "python");
    assert!(plain.title.is_none());
    assert!(!plain.show_line_numbers);
    assert!(plain.highlight_lines.is_empty());

    // A fence with no language but with attributes must not mistake the
    // first attribute for the language.
    let titled = FenceInfo::parse(r#"title="notes.txt""#);
    assert_eq!(titled.lang, "plaintext");
    assert_eq!(titled.title.as_deref(), Some("notes.txt"));

    // Attached range, single quotes, and a reversed range that is ignored.
    let attached = FenceInfo::parse("go{3} title='a b.go'");
    assert_eq!(attached.lang, "go");
    assert_eq!(attached.title.as_deref(), Some("a b.go"));
    assert_eq!(attached.highlight_lines, vec![3]);
    assert!(FenceInfo::parse("go{9-2}").highlight_lines.is_empty());
}

#[test]
fn test_a_hostile_highlight_range_cannot_exhaust_memory() {
    // `{1-4000000000}` is four keystrokes in an untrusted document.
    let f = FenceInfo::parse("rust {1-4000000000}");
    assert_eq!(f.highlight_lines.len(), MAX_HIGHLIGHT_LINES);
}

#[test]
fn test_code_fence_metadata_reaches_the_proto_as_typed_nodes() {
    let md = "```rust title=\"src/main.rs\" showLineNumbers {2}\nlet a = 1;\nlet b = 2;\nlet c = 3;\n```\n";
    let nodes = convert_markdown_to_uinodes(md, "/docs");
    let boxes = find_all(&nodes, |n| n.data_attributes().get("code-language").is_some());
    assert_eq!(boxes.len(), 1, "expected exactly one code card");
    let code_box = &boxes[0];

    assert_eq!(code_box.data_attributes().get("code-language").unwrap(), "rust");
    assert_eq!(code_box.data_attributes().get("code-title").unwrap(), "src/main.rs");
    assert_eq!(code_box.data_attributes().get("code-line-numbers").unwrap(), "true");
    assert_eq!(code_box.data_attributes().get("code-highlight-lines").unwrap(), "2");

    // The title must be a real node, not only a data attribute: a mobile
    // runtime has no stylesheet to render `data-code-title` with.
    let titles = find_all(&nodes, |n| n.text_value() == "src/main.rs");
    assert!(!titles.is_empty(), "the fence title must be rendered");

    // Line numbers must be real nodes for the same reason -- CSS counters
    // and `::before` are web-only.
    let listing = code_box
        .children()
        .iter()
        .find(|c| c.semantic_tag() == SemanticTag::Pre)
        .expect("expected a Pre listing")
        .to_owned();
    assert_eq!(listing.children().len(), 3, "one row per source line");
    let row_0 = listing.children().get(0).unwrap().to_owned();
    assert_eq!(row_0.children().get(0).unwrap().text_value(), "1");
    assert_eq!(row_0.children().get(1).unwrap().text_value(), "let a = 1;");

    // The highlighted row is distinguished by a typed background, not a
    // class selector that only the web stylesheet defines.
    let row_1 = listing.children().get(1).unwrap().to_owned();
    assert_eq!(
        row_1.layout_style().background_color().token_key(),
        TOKEN_SURFACE_VARIANT,
        "a highlighted line needs a typed background"
    );
}

#[test]
fn test_a_plain_fence_still_lowers_to_a_single_pre_node() {
    let md = "```rust\nlet a = 1;\n```\n";
    let nodes = convert_markdown_to_uinodes(md, "/docs");
    let pres = find_all(&nodes, |n| n.semantic_tag() == SemanticTag::Pre);
    assert_eq!(pres.len(), 1);
    assert_eq!(pres[0].text_value(), "let a = 1;");
    assert!(pres[0].children().is_empty(), "no gutter means no per-line rows");
}

#[test]
fn test_a_callout_is_built_in_document_order_with_typed_styling() {
    let md = "> [!WARNING]\n> First body line.\n>\n> Second body line.\n";
    let nodes = convert_markdown_to_uinodes(md, "/docs");
    let callout = nodes
        .iter()
        .find(|n| n.class_selectors().iter().any(|c| c == "ae-callout-warning"))
        .expect("expected a warning callout");

    // Child 0 is the badge; the body follows. The previous implementation
    // rebuilt the quote at End(BlockQuote) and reversed this.
    let first = callout.children().get(0).unwrap().to_owned();
    let badge = first.children().get(0).unwrap().to_owned();
    assert!(badge.text_value().contains("Warning"), "the badge must come first");
    let second = callout.children().get(1).unwrap().to_owned();
    assert_eq!(second.text_value(), "First body line.");
    let third = callout.children().get(2).unwrap().to_owned();
    assert_eq!(third.text_value(), "Second body line.");

    // The marker itself must not survive into the rendered text.
    assert!(
        find_all(&nodes, |n| n.text_value().contains("[!WARNING]")).is_empty(),
        "the [!WARNING] marker must be stripped"
    );

    // Styling must be typed, because `ae-callout-*` is defined only in the
    // web stylesheet and resolves to nothing on Compose or SwiftUI.
    assert_eq!(callout.a11y_role(), "alert");
    assert_eq!(callout.layout_style().background_color().token_key(), "color-warning-subtle");
    assert_eq!(callout.layout_style().border_sides().start().color().token_key(), "color-warning");
    assert!(callout.layout_style().border_sides().start().width() > 0.0);
}

#[test]
fn test_every_callout_kind_gets_a_distinct_accent() {
    let md = "> [!NOTE]\n> n\n\n> [!TIP]\n> t\n\n> [!IMPORTANT]\n> i\n\n> [!WARNING]\n> w\n\n> [!CAUTION]\n> c\n";
    let nodes = convert_markdown_to_uinodes(md, "/docs");
    let callouts: Vec<_> =
        nodes.iter().filter(|n| n.class_selectors().iter().any(|c| c == "ae-callout")).collect();
    assert_eq!(callouts.len(), 5, "all five GitHub alert kinds must be recognised");
    let mut accents: Vec<String> =
        callouts.iter().map(|c| c.layout_style().accent_color().token_key().to_string()).collect();
    accents.sort();
    accents.dedup();
    assert_eq!(accents.len(), 5, "each kind needs its own accent token");
}

#[test]
fn test_nesting_past_the_ceiling_is_refused_rather_than_recursed() {
    // 200 nested blockquotes: two hundred characters of untrusted input.
    let md = format!("{} deep\n", ">".repeat(200));
    let mut sink = DiagnosticSink::new();
    let mut meta = DocMetadata::default();
    let nodes = convert_markdown_to_uinodes_single_pass_with_sink(
        &md, "/docs", "deep.md", &mut meta, &mut sink,
    );

    fn depth(node: layout_rust_proto::UINodeView<'_>) -> usize {
        1 + node.children().iter().map(depth).max().unwrap_or(0)
    }
    let deepest = nodes.iter().map(|n| depth(n.as_view())).max().unwrap_or(0);
    assert!(
        deepest <= MAX_NESTING_DEPTH + 4,
        "tree depth {deepest} exceeded the ceiling of {MAX_NESTING_DEPTH}"
    );

    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE3004"),
        "refusing to nest must be reported, not silent"
    );
    assert_eq!(
        sink.diagnostics().iter().filter(|d| d.code == "AE3004").count(),
        1,
        "one diagnostic per document, not one per refused container"
    );

    // The content is flattened, not dropped.
    assert!(
        !find_all(&nodes, |n| n.text_value().contains("deep")).is_empty(),
        "content past the ceiling must survive"
    );
}

#[test]
fn test_the_doc_shell_state_keys_are_seeded_before_first_paint() {
    let md = "# Title\n\nBody.\n";
    let (screen, _) = build_markdown_screen_pure_pb(md, Some("guide.md"), None, None, "Docs", &[]);

    for key in ["__ae_doc_drawer_open", "__ae_doc_search_modal_open", "__ae_doc_search_query"] {
        assert!(
            screen.initial_state().contains_key(key),
            "`{key}` is read by the doc shell and must be seeded; a typed state \
                 store does not treat absent and false as the same thing"
        );
    }
    assert!(!screen.initial_state().get("__ae_doc_drawer_open").unwrap().bool_value());
    assert!(!screen.initial_state().get("__ae_doc_search_modal_open").unwrap().bool_value());
    assert_eq!(screen.initial_state().get("__ae_doc_search_query").unwrap().string_value(), "");
}

#[test]
fn test_every_set_state_key_in_the_tree_is_seeded() {
    // The generalising form of the test above: a key written by a tap but
    // never seeded is a control that does nothing until its first use.
    let md = "# T\n\n=== \"JSX\"\n\n```jsx\nconst a = 1;\n```\n\n=== \"Kotlin\"\n\n```kotlin\nval a = 1\n```\n\n```rust\nfn main() {}\n```\n\n```mermaid\nflowchart TD\n  A --> B\n```\n";
    let (screen, _) = build_markdown_screen_pure_pb(md, Some("guide.md"), None, None, "Docs", &[]);

    fn gather_cmd(cmd: layout_rust_proto::CommandView<'_>, keys: &mut Vec<String>) {
        match cmd.r#type() {
            CommandType::SetState => keys.push(cmd.set_state_params().key().to_string()),
            CommandType::ToggleState => keys.push(cmd.toggle_state_params().key().to_string()),
            CommandType::Delayed if cmd.has_delayed_command_params() => {
                if cmd.delayed_command_params().has_command() {
                    gather_cmd(cmd.delayed_command_params().command(), keys);
                }
            }
            _ => {}
        }
    }

    fn gather(node: layout_rust_proto::UINodeView<'_>, keys: &mut Vec<String>) {
        for action in node.actions().iter() {
            for cmd in action.commands().iter() {
                gather_cmd(cmd, keys);
            }
        }
        for child in node.children().iter() {
            gather(child, keys);
        }
    }
    let mut keys = Vec::new();
    gather(screen.root(), &mut keys);
    keys.sort();
    keys.dedup();
    assert!(!keys.is_empty(), "the fixture should produce state writers");

    for key in keys {
        if key == "sys.theme" {
            continue;
        }
        assert!(
            screen.initial_state().contains_key(key.as_str()),
            "`{key}` is written by a tap but never seeded in UIScreen.initial_state"
        );
    }
}

#[test]
fn test_a_tab_group_does_not_shift_the_line_numbers_of_later_diagnostics() {
    let md = "# T\n\n=== \"A\"\n\n```rust\nlet a = 1;\nlet b = 2;\nlet c = 3;\n```\n\n=== \"B\"\n\n```rust\nlet d = 4;\n```\n\nAfter.\n";
    let (rewritten, groups) = extract_markdown_tab_blocks(md);
    assert_eq!(groups.len(), 1);
    assert_eq!(
        rewritten.lines().count(),
        md.lines().count(),
        "the tab-group substitution must preserve the document's line count, \
             or every diagnostic after it points at the wrong line"
    );
    assert_eq!(
        rewritten.lines().position(|l| l.trim() == "After."),
        md.lines().position(|l| l.trim() == "After."),
        "content after a tab group must keep its original line number"
    );
}

#[test]
fn test_block_html_comments_are_hidden_even_between_a_tab_header_and_its_fence() {
    let md = "# T\n\n=== \"A\"\n\n<!-- snippet: expr\n@State private var on = false\n-->\n```swift\nToggle(\"On\", isOn: $on)\n```\n\n<!-- one line -->\n=== \"B\"\n\n```kotlin\nText(\"b\")\n```\n\nAfter.\n\n```md\n<!-- kept inside a fence -->\n```\n";
    let (rewritten, groups) = extract_markdown_tab_blocks(md);
    assert_eq!(groups.len(), 1, "{rewritten}");
    assert_eq!(groups[0].len(), 2, "{groups:?}");
    assert_eq!(groups[0][0].1, "swift");
    assert_eq!(groups[0][0].2, "Toggle(\"On\", isOn: $on)");
    assert_eq!(rewritten.lines().count(), md.lines().count());
    assert!(!rewritten.contains("@State"), "{rewritten}");
    assert!(rewritten.contains("<!-- kept inside a fence -->"), "{rewritten}");
    let nodes = convert_markdown_to_uinodes(md, "/docs");
    assert!(find_all(&nodes, |n| n.text_value().contains("snippet")).is_empty());
}

#[test]
fn test_inline_html_formatting_lowers_to_typed_styles_not_stray_classes() {
    let md = "Press <kbd>Ctrl</kbd> and <mark>note this</mark> and <sub>x</sub>.\n";
    let nodes = convert_markdown_to_uinodes(md, "/docs");

    let kbd = find_all(&nodes, |n| n.text_value() == "Ctrl");
    assert_eq!(kbd.len(), 1);
    assert_eq!(kbd[0].semantic_tag(), SemanticTag::Kbd);
    // A `<kbd>` that is only a class name is invisible on mobile.
    assert!(kbd[0].layout_style().padding().left().dp() > 0.0, "kbd needs typed padding");
    assert_eq!(
        kbd[0].layout_style().border_sides().top().color().token_key(),
        TOKEN_OUTLINE,
        "kbd needs a typed border"
    );

    let mark = find_all(&nodes, |n| n.text_value() == "note this");
    assert_eq!(mark.len(), 1);
    assert!(
        !mark[0].layout_style().background_color().token_key().is_empty(),
        "mark needs a typed background"
    );

    let sub = find_all(&nodes, |n| n.text_value() == "x");
    assert_eq!(sub.len(), 1);
    assert_eq!(sub[0].semantic_tag(), SemanticTag::Sub);
}

#[test]
fn test_table_cells_carry_typed_padding_and_rules() {
    let md = "| A | B |\n|---|---|\n| 1 | 2 |\n";
    let nodes = convert_markdown_to_uinodes(md, "/docs");
    let cells = find_all(&nodes, |n| matches!(n.semantic_tag(), SemanticTag::Td | SemanticTag::Th));
    assert_eq!(cells.len(), 4);
    for cell in &cells {
        // Android's StyleResolver resolves class selectors only: there are
        // no `th, td` tag rules, so untyped padding never applied there.
        assert!(
            cell.layout_style().padding().top().dp() > 0.0,
            "every cell needs typed padding, not a `td` CSS rule"
        );
        assert!(
            cell.layout_style().border_sides().bottom().width() > 0.0,
            "every cell needs a typed bottom rule"
        );
    }
    let header = cells.iter().find(|c| c.semantic_tag() == SemanticTag::Th).unwrap();
    assert!(
        header.layout_style().border_sides().bottom().width()
            > cells
                .iter()
                .find(|c| c.semantic_tag() == SemanticTag::Td)
                .unwrap()
                .layout_style()
                .border_sides()
                .bottom()
                .width(),
        "the header rule should be heavier than a body rule"
    );
}

#[test]
fn test_slugify_lowercases_unicode_headings() {
    assert_eq!(slugify("ÉTÉ"), "été");
    assert_eq!(slugify("Café & Résumé"), "café-résumé");
    assert_eq!(slugify("Überblick über Aether"), "überblick-über-aether");
}

#[test]
fn test_image_missing_alt_text_emits_ae3005_with_line_span() {
    let md = "# Title\n\nParagraph before.\n\n![](/assets/no-alt.png \"Tooltip only\")\n";
    let mut meta = DocMetadata::default();
    let mut sink = DiagnosticSink::new();
    let nodes = convert_markdown_to_uinodes_single_pass_with_sink(
        md,
        "/docs",
        "missing_alt.md",
        &mut meta,
        &mut sink,
    );
    assert!(!nodes.is_empty());
    assert_eq!(sink.diagnostics.len(), 1);
    let diag = &sink.diagnostics[0];
    assert_eq!(diag.code, "AE3005");
    assert!(diag.message.contains("/assets/no-alt.png"));
    assert_eq!(diag.span.line, 5);
}

#[test]
fn test_image_populates_intrinsic_dimensions_from_metadata_cache() {
    aether_common::update_image_metadata_cache(
        "/assets/cached-diagram.png",
        aether_common::ImageMetadataEntry {
            width: 1440,
            height: 900,
            aspect_ratio: 1.6,
            format: aether_common::ImageFormat::Png,
            placeholder: "data:image/svg+xml;utf8,<svg/>".to_string(),
            srcset: "/assets/cached-diagram-720w.webp 720w, /assets/cached-diagram.png 1440w"
                .to_string(),
            file_size: 42_000,
            modified_secs: 1_700_000_000,
        },
    );
    let md = "![Cached Diagram](/assets/cached-diagram.png)\n";
    let nodes = convert_markdown_to_uinodes(md, "/docs");
    let imgs = find_all(&nodes, |n| n.r#type() == NodeType::Image);
    assert_eq!(imgs.len(), 1);
    let img = &imgs[0];
    assert_eq!(img.image_width(), 1440);
    assert_eq!(img.image_height(), 900);
    assert!((img.layout_style().aspect_ratio() - 1.6).abs() < 1e-5);
    assert_eq!(img.image_placeholder(), "data:image/svg+xml;utf8,<svg/>");
    assert!(img.image_srcset().contains("1440w"));
}

#[test]
fn test_link_title_sets_node_title_without_duplicating_a11y_hint() {
    let md = "Read the [Internal Guide](/docs/guide \"Architecture Overview\") or [External Spec](https://example.com/spec \"W3C Spec\").\n";
    let nodes = convert_markdown_to_uinodes(md, "/docs");
    let links = find_all(&nodes, |n| n.semantic_tag() == SemanticTag::A);
    assert_eq!(links.len(), 2);

    let internal = links.iter().find(|l| l.url() == "/docs/guide").unwrap();
    assert_eq!(internal.node_title(), "Architecture Overview");
    assert_eq!(internal.a11y_hint(), "", "Internal link must not copy node_title into a11y_hint");

    let external = links.iter().find(|l| l.url() == "https://example.com/spec").unwrap();
    assert_eq!(external.node_title(), "W3C Spec");
    assert_eq!(
        external.a11y_hint(),
        "Opens in external browser",
        "External link should carry distinct handoff context in a11y_hint"
    );
}

#[test]
fn test_i1_i3_typed_layout_styles_and_tracking_types() {
    let md = r#"# Idiomatic Proto

> Standard quote

> [!NOTE]
> Callout body

=== "Rust"

```rust
let x = 1;
```

=== "Go"

```go
x := 1
```

```rust
fn standalone() {}
```

```mermaid
flowchart TD
  A --> B
```

| Col 1 | Col 2 |
|---|---|
| `inline()` | <kbd>Enter</kbd> |
"#;
    let nodes = convert_markdown_to_uinodes(md, "/docs");

    // Standard Blockquote has typed start border + background.
    let bq = find_all(&nodes, |n| {
        n.semantic_tag() == SemanticTag::Blockquote && n.tracking_type().is_empty()
    });
    assert_eq!(bq.len(), 1);
    assert!(bq[0].layout_style().border_sides().start().width() > 0.0);
    assert_eq!(bq[0].layout_style().background_color().token_key(), TOKEN_SURFACE_VARIANT);

    // Callout has tracking_type = "Callout" and typed radius.
    let callouts = find_all(&nodes, |n| n.tracking_type() == "Callout");
    assert_eq!(callouts.len(), 1);
    assert!(callouts[0].layout_style().radius().top_left().dp() > 0.0);

    // Tab group has tracking_type = "Tabs" and typed surface card styling.
    let tabs = find_all(&nodes, |n| n.tracking_type() == "Tabs");
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs[0].layout_style().background_color().token_key(), TOKEN_SURFACE);

    // CodeBlock has tracking_type = "CodeBlock", `.ae-doc-code-block`, no outer padding, and
    // monospace Pre pinned to LTR.
    let code_blocks = find_all(&nodes, |n| n.tracking_type() == "CodeBlock");
    assert!(!code_blocks.is_empty());
    for cb in &code_blocks {
        assert!(cb.class_selectors().iter().any(|c| c == "ae-doc-code-block"));
        assert!(!cb.layout_style().has_padding());
    }
    let pre = find_all(&nodes, |n| n.semantic_tag() == SemanticTag::Pre);
    assert!(!pre.is_empty());
    for p in &pre {
        assert_eq!(p.layout_style().text_style().font_family(), "monospace");
        assert_eq!(p.layout_style().layout_direction(), LayoutDirection::Ltr);
    }

    // A fence a native view package draws is tracked as its component, with typed surface card
    // styling.
    let mermaid_cards = find_all(&nodes, |n| n.tracking_type() == "MermaidLive");
    assert_eq!(mermaid_cards.len(), 1);
    assert_eq!(mermaid_cards[0].layout_style().background_color().token_key(), TOKEN_SURFACE);

    // Table has tracking_type = "Table".
    let tables = find_all(&nodes, |n| n.tracking_type() == "Table");
    assert_eq!(tables.len(), 1);

    // Inline code has SemanticTag::Code, monospace font, and pill background.
    let inline_code = find_all(&nodes, |n| n.semantic_tag() == SemanticTag::Code);
    assert_eq!(inline_code.len(), 1);
    assert_eq!(inline_code[0].layout_style().text_style().font_family(), "monospace");
    assert_eq!(inline_code[0].layout_style().background_color().token_key(), TOKEN_SURFACE_VARIANT);
}

#[test]
fn test_i2_zero_script_payload_across_compiled_screen() {
    let md = "# Doc\n\n## Section\n\nBody.\n";
    let (screen, _) =
        build_markdown_screen_pure_pb(md, Some("guide.md"), Some("/docs/guide"), None, "Docs", &[]);

    fn assert_no_script_payload(node: layout_rust_proto::UINodeView<'_>) {
        for act in node.actions().iter() {
            assert!(
                act.script_payload().is_empty(),
                "Node `{}` still carries legacy script_payload: `{}`",
                node.id(),
                act.script_payload()
            );
        }
        for child in node.children().iter() {
            assert_no_script_payload(child);
        }
    }

    assert_no_script_payload(screen.root());

    // Verify search result template specifically uses typed Navigate + SetState commands.
    let mut search_repeaters = Vec::new();
    collect(screen.root(), &mut search_repeaters, &|n| n.id() == "ae_search_results_repeater");
    assert_eq!(search_repeaters.len(), 1);
    let tmpl = search_repeaters[0].children().get(0).unwrap();
    let act = tmpl.actions().get(0).unwrap();
    assert_eq!(act.commands().len(), 3);
    assert_eq!(act.commands().get(0).unwrap().r#type(), CommandType::Navigate);
    assert_eq!(
        act.commands().get(0).unwrap().navigate_params().screen_id_expr().ident_expr().name(),
        "item.route"
    );
}

#[test]
fn test_i4_sidebar_subtree_invariance_across_pages() {
    use protobuf::Serialize;

    let manifest_json = r#"{
            "categories": [
                {
                    "category": "Getting Started",
                    "items": [
                        {"title": "Intro", "file": "intro.md", "slug": "intro", "route": "/docs/intro"},
                        {"title": "Guide", "file": "guide.md", "slug": "guide", "route": "/docs/guide"}
                    ]
                }
            ]
        }"#;
    let manifest: DocsManifest = serde_json::from_str(manifest_json).unwrap();
    let sidebar = crate::doc_shell::build_immutable_doc_sidebar(
        Some(&manifest),
        &[],
        "/",
        "Back to Docs",
        "/docs",
    );

    let (screen_a, _) = build_markdown_screen_pure_pb_with_sidebar(
        "# Intro\n\nParagraph one.\n\n## Sub\n\nMore text.\n",
        Some("intro.md"),
        Some("/docs/intro"),
        Some(&sidebar),
        Some(&manifest),
        "Docs",
        &[],
    );
    let (screen_b, _) = build_markdown_screen_pure_pb_with_sidebar(
        "# Guide\n\n```rust\nfn main() {}\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |\n",
        Some("guide.md"),
        Some("/docs/guide"),
        Some(&sidebar),
        Some(&manifest),
        "Docs",
        &[],
    );

    let mut desktop_a = Vec::new();
    let mut desktop_b = Vec::new();
    collect(screen_a.root(), &mut desktop_a, &|n| n.id() == "ae_doc_sidebar");
    collect(screen_b.root(), &mut desktop_b, &|n| n.id() == "ae_doc_sidebar");
    assert_eq!(desktop_a.len(), 1);
    assert_eq!(desktop_b.len(), 1);
    assert_eq!(
        desktop_a[0].serialize().unwrap().to_vec(),
        desktop_b[0].serialize().unwrap().to_vec(),
        "Desktop sidebar subtree must be 100% byte-for-byte identical across pages"
    );

    let mut mobile_a = Vec::new();
    let mut mobile_b = Vec::new();
    collect(screen_a.root(), &mut mobile_a, &|n| n.id() == "ae_doc_drawer");
    collect(screen_b.root(), &mut mobile_b, &|n| n.id() == "ae_doc_drawer");
    assert_eq!(mobile_a.len(), 1);
    assert_eq!(mobile_b.len(), 1);
    assert_eq!(
        mobile_a[0].serialize().unwrap().to_vec(),
        mobile_b[0].serialize().unwrap().to_vec(),
        "Mobile drawer subtree must be 100% byte-for-byte identical across pages"
    );
}

#[test]
fn test_c1_frontmatter_bom_yaml_escaping_and_custom_state() {
    let md = "\u{feff}---\ntitle: \"Hello \\\"Aether\\\" #1\" # trailing comment\ndescription: 'It''s fast'\nsidebar_title: Quickstart # comment\ntags: [rust, \"upb, arena\", 'zero-copy'] # inline array\nstate.active_sdk: \"kotlin\"\nstate.beta_enabled: true\n---\n# Heading\n";
    let (screen, title) =
        build_markdown_screen_pure_pb(md, Some("guide.md"), Some("/docs/guide"), None, "Docs", &[]);
    assert_eq!(title, "Hello \"Aether\" #1");

    let (meta, _) = extract_markdown_metadata(md);
    assert_eq!(meta.title, "Hello \"Aether\" #1");
    assert_eq!(meta.description, "It's fast");
    assert_eq!(meta.sidebar_title, "Quickstart");
    assert_eq!(meta.tags, vec!["rust", "upb, arena", "zero-copy"]);

    assert_eq!(screen.initial_state().get("active_sdk").unwrap().string_value(), "kotlin");
    assert!(screen.initial_state().get("beta_enabled").unwrap().bool_value());
}

#[test]
fn frontmatter_list_and_object_state_is_native_not_json_text() {
    let md = "---\ntitle: T\nstate.items: [{\"id\": \"007\", \"n\": 1, \"x\": 1.5}, []] # rows\nstate.cfg: {\"on\": true, \"tags\": [\"a\"]}\nstate.empty: {}\nstate.quoted: \"[1, 2]\"\nstate.yaml_flow: [a, b]\nstate.overridden: [1]\nstate.overridden: plain\n---\n# Heading\n";
    let (screen, _) =
        build_markdown_screen_pure_pb(md, Some("s.md"), Some("/docs/s"), None, "Docs", &[]);
    let state = screen.initial_state();
    let json = |k: &str| aether_literal_json::literal_value_to_json(&state.get(k).unwrap());

    let items = state.get("items").unwrap();
    assert!(items.has_list_value() && !items.has_string_value(), "{items:?}");
    assert_eq!(json("items"), serde_json::json!([{ "id": "007", "n": 1, "x": 1.5 }, []]));
    let first = items.list_value().items().get(0).unwrap();
    assert!(first.struct_value().fields().get("n").unwrap().has_int_value());
    assert!(first.struct_value().fields().get("x").unwrap().has_double_value());

    assert!(state.get("cfg").unwrap().has_struct_value());
    assert_eq!(json("cfg"), serde_json::json!({ "on": true, "tags": ["a"] }));
    assert!(state.get("empty").unwrap().has_struct_value());

    // Quoted text is a string whatever it spells; YAML flow that is not
    // JSON stays the scalar text it always was.
    assert_eq!(state.get("quoted").unwrap().string_value(), "[1, 2]");
    assert_eq!(state.get("yaml_flow").unwrap().string_value(), "[a, b]");
    // The last line for a key wins.
    assert_eq!(state.get("overridden").unwrap().string_value(), "plain");
}

#[test]
fn test_c2_c3_four_backtick_fences_indented_tabs_and_custom_admonition_titles() {
    let md = r#"# Fences & Admonitions

````markdown
=== "Not a real tab"
````

=== "Indented Rust"
    ```rust
    let indented = 42;
    ```

:::note Architecture Note
Custom admonition body.
:::

:::tip[Performance Tip]
Fast path enabled.
:::
"#;
    let nodes = convert_markdown_to_uinodes(md, "/docs");

    // Only 1 real tab group should be extracted; the one inside ````markdown is literal code.
    let tabs = find_all(&nodes, |n| n.tracking_type() == "Tabs");
    assert_eq!(tabs.len(), 1);

    // Indented fenced code block inside tab panel must lower as a Pre node, not literal
    // backticks.
    let pres = find_all(&nodes, |n| n.semantic_tag() == SemanticTag::Pre);
    assert!(
        pres.iter().any(|p| p.text_value().contains("let indented = 42;")),
        "4-space indented fence inside tab panel must lower to Pre code block"
    );

    // Custom admonition titles must appear in the callout header badges.
    let arch_badge = find_all(&nodes, |n| n.text_value().contains("Architecture Note"));
    assert_eq!(arch_badge.len(), 1);
    let perf_badge = find_all(&nodes, |n| n.text_value().contains("Performance Tip"));
    assert_eq!(perf_badge.len(), 1);
}

#[test]
fn test_c4_multi_tag_inline_html_and_attributes() {
    let md = "Press <kbd>Ctrl</kbd> + <kbd>K</kbd> to open search.\n\n<details open><summary>Advanced Options</summary>\n\nHidden body.\n</details>\n\n<img src=\"/assets/arch.png\" alt=\"Architecture\" width=\"640\" height=\"360\" />\n";
    let nodes = convert_markdown_to_uinodes(md, "/docs");

    let kbds = find_all(&nodes, |n| n.semantic_tag() == SemanticTag::Kbd);
    assert_eq!(kbds.len(), 2);
    assert_eq!(kbds[0].text_value(), "Ctrl");
    assert_eq!(kbds[1].text_value(), "K");

    let details = find_all(&nodes, |n| n.semantic_tag() == SemanticTag::Details);
    assert_eq!(details.len(), 1);
    assert!(details[0].details_open());
    let summaries = find_all(&nodes, |n| n.semantic_tag() == SemanticTag::Summary);
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].text_value(), "Advanced Options");

    let imgs = find_all(&nodes, |n| n.r#type() == NodeType::Image);
    assert_eq!(imgs.len(), 1);
    assert_eq!(imgs[0].url(), "/assets/arch.png");
    assert_eq!(imgs[0].a11y_label(), "Architecture");
    assert_eq!(imgs[0].image_width(), 640);
    assert_eq!(imgs[0].image_height(), 360);
}

#[test]
fn test_c5_nested_blockquote_callout_isolation_and_formatted_marker() {
    let md = "> Outer quote\n> > [!NOTE]\n> > **Bold** callout body\n";
    let nodes = convert_markdown_to_uinodes(md, "/docs");

    // Outer remains a standard Blockquote; inner becomes a Callout.
    let outer_bqs = find_all(&nodes, |n| {
        n.semantic_tag() == SemanticTag::Blockquote && n.tracking_type().is_empty()
    });
    assert_eq!(outer_bqs.len(), 1);
    let inner_callouts = find_all(&nodes, |n| n.tracking_type() == "Callout");
    assert_eq!(inner_callouts.len(), 1);

    // The [!NOTE] marker was followed by **Bold** on the next line; the empty leading
    // text + Br before **Bold** must be stripped cleanly.
    let body_p = inner_callouts[0].children().get(1).unwrap();
    let first_inline = body_p.children().get(0).unwrap();
    assert_eq!(
        first_inline.semantic_tag(),
        SemanticTag::Strong,
        "Leading empty Span + Br before **Bold** must be stripped"
    );
}

#[test]
fn test_frontmatter_lang_and_dir_pinning() {
    let md = "---\ntitle: Arabic Guide\nlang: ar_EG\ndir: RTL\n---\n\n# مرحبا\n";
    let mut sink = DiagnosticSink::new();
    let (screen, _) = build_markdown_screen(md, ScreenBuildOptions::default(), &mut sink);
    assert_eq!(screen.language_tag().to_str().unwrap(), "ar-EG");
    assert_eq!(screen.layout_direction(), layout_rust_proto::LayoutDirection::Rtl);

    let md_invalid = "---\ntitle: Invalid Lang\nlang: not a tag!!!\n---\n\n# Hello\n";
    let (screen_inv, _) =
        build_markdown_screen(md_invalid, ScreenBuildOptions::default(), &mut sink);
    assert_eq!(screen_inv.language_tag().to_str().unwrap(), "");
    assert_eq!(screen_inv.layout_direction(), layout_rust_proto::LayoutDirection::Unspecified);
}

#[test]
fn test_arabic_rtl_logical_accents_nav_drawer_and_ltr_code() {
    let md = r#"---
title: دليل البدء
lang: ar
---

# دليل البدء

## نظرة عامة

### تفاصيل إضافية

> اقتباس عادي

> [!NOTE]
> ملاحظة مهمة

```rust
fn main() {
    println!("hello");
}
```

```rust showlinenumbers
let x = 1;
```
"#;
    let mut sink = DiagnosticSink::new();
    let manifest_json = r#"{
            "categories": [
                {
                    "category": "الأساسيات",
                    "items": [
                        {"title": "السابق", "file": "prev.md", "slug": "prev", "route": "/docs/prev"},
                        {"title": "الحالي", "file": "current.md", "slug": "current", "route": "/docs/current"},
                        {"title": "التالي", "file": "next.md", "slug": "next", "route": "/docs/next"}
                    ]
                }
            ]
        }"#;
    let manifest: DocsManifest = serde_json::from_str(manifest_json).unwrap();
    let opts = ScreenBuildOptions {
        current_file: Some("current.md"),
        current_route: Some("/docs/current"),
        docs_manifest: Some(&manifest),
        ..Default::default()
    };
    let (screen, _) = build_markdown_screen(md, opts, &mut sink);
    assert_eq!(screen.language_tag().to_str().unwrap(), "ar");

    // 1. Mobile drawer opens from the right ("right" side) in an Arabic RTL document.
    let mut drawers = Vec::new();
    collect(screen.root(), &mut drawers, &|n| n.id() == "ae_doc_drawer");
    assert_eq!(drawers.len(), 1);
    assert_eq!(drawers[0].drawer_direction(), "right");

    // 2. H3 TOC links use logical start padding (`padding.start == 12.0`).
    let mut h3_toc_links = Vec::new();
    collect(screen.root(), &mut h3_toc_links, &|n| {
        n.semantic_tag() == SemanticTag::A && n.text_value() == "تفاصيل إضافية"
    });
    assert_eq!(h3_toc_links.len(), 2, "expected both mobile and desktop TOC links for H3");
    for link in &h3_toc_links {
        assert_eq!(link.layout_style().padding().start().dp(), 12.0);
        assert_eq!(link.layout_style().padding().left().dp(), 0.0);
    }

    // 3. Blockquote and Callout use logical start border (`border_sides.start`).
    let mut bqs = Vec::new();
    collect(screen.root(), &mut bqs, &|n| {
        n.semantic_tag() == SemanticTag::Blockquote && n.tracking_type().is_empty()
    });
    assert_eq!(bqs.len(), 1);
    assert!(bqs[0].layout_style().border_sides().start().width() > 0.0);
    assert_eq!(bqs[0].layout_style().border_sides().left().width(), 0.0);

    let mut callouts = Vec::new();
    collect(screen.root(), &mut callouts, &|n| n.tracking_type() == "Callout");
    assert_eq!(callouts.len(), 1);
    assert!(callouts[0].layout_style().border_sides().start().width() > 0.0);
    assert_eq!(callouts[0].layout_style().border_sides().left().width(), 0.0);

    // 4. All fenced code `<pre>` containers are pinned to LTR inside an RTL document.
    let mut pres = Vec::new();
    collect(screen.root(), &mut pres, &|n| n.semantic_tag() == SemanticTag::Pre);
    assert_eq!(pres.len(), 2);
    for pre in &pres {
        assert_eq!(pre.layout_style().layout_direction(), LayoutDirection::Ltr);
    }

    // 5. Footer navigation cards mirror Previous/Next directional arrows and include category
    //    labels in RTL.
    let mut prev_labels = Vec::new();
    collect(screen.root(), &mut prev_labels, &|n| n.id() == "ae_doc_prev_label");
    assert_eq!(prev_labels.len(), 1);
    assert_eq!(prev_labels[0].text_value(), "▶ Previous · الأساسيات");

    let mut next_labels = Vec::new();
    collect(screen.root(), &mut next_labels, &|n| n.id() == "ae_doc_next_label");
    assert_eq!(next_labels.len(), 1);
    assert_eq!(next_labels[0].text_value(), "الأساسيات · Next ◀");
}

#[test]
fn test_doc_chrome_localizes_shell_labels_banner_lang_and_search_url() {
    let md = "---\ntitle: Inicio\n---\n\n# Inicio\n\n## Resumen\n\nHola.\n";
    let mut strings = std::collections::BTreeMap::new();
    strings.insert("aether.docs.on_this_page".to_string(), "En esta página".to_string());
    strings.insert("aether.docs.search".to_string(), "Buscar".to_string());
    strings.insert("aether.docs.next".to_string(), "Siguiente".to_string());
    let chrome = crate::doc_shell::DocChrome {
        locale: "es".to_string(),
        strings,
        untranslated_banner: Some("Esta página aún no está traducida.".to_string()),
        content_lang: Some("es".to_string()),
        search_index_url: None,
    };
    let manifest: DocsManifest = serde_json::from_str(
        r#"{"categories":[{"category":"A","items":[
                {"title":"Cur","file":"current.md","slug":"current","route":"/docs/current"},
                {"title":"Nxt","file":"next.md","slug":"next","route":"/docs/next"}]}]}"#,
    )
    .unwrap();
    let mut sink = DiagnosticSink::new();
    let opts = ScreenBuildOptions {
        current_file: Some("current.md"),
        current_route: Some("/docs/current"),
        docs_manifest: Some(&manifest),
        chrome: Some(&chrome),
        ..Default::default()
    };
    let (screen, _) = build_markdown_screen(md, opts, &mut sink);
    assert_eq!(screen.language_tag().to_str().unwrap(), "es");

    let mut toc_titles = Vec::new();
    collect(screen.root(), &mut toc_titles, &|n| n.id() == "ae_doc_toc_title");
    assert!(!toc_titles.is_empty());
    assert_eq!(toc_titles[0].text_value(), "En esta página");

    let mut next_labels = Vec::new();
    collect(screen.root(), &mut next_labels, &|n| n.id() == "ae_doc_next_label");
    assert_eq!(next_labels[0].text_value(), "A · Siguiente ▶");

    let mut pickers = Vec::new();
    collect(screen.root(), &mut pickers, &|n| n.id() == "ae_doc_lang_picker");
    assert_eq!(pickers.len(), 1);
    assert_eq!(pickers[0].text_value(), "es");
    assert_eq!(pickers[0].select_options().len(), 4);

    let mut callouts = Vec::new();
    collect(screen.root(), &mut callouts, &|n| n.tracking_type() == "Callout");
    assert_eq!(callouts.len(), 1, "untranslated banner renders as a NOTE callout");

    let fetch_urls: Vec<String> =
        screen.resources().iter().map(|r| r.fetch_url().to_string()).collect();
    assert!(fetch_urls.iter().any(|u| u.ends_with("/search_index.json?lang=es")), "{fetch_urls:?}");

    // The guard restores English defaults for the next build on this thread.
    let mut sink2 = DiagnosticSink::new();
    let opts2 = ScreenBuildOptions {
        current_file: Some("current.md"),
        current_route: Some("/docs/current"),
        docs_manifest: Some(&manifest),
        ..Default::default()
    };
    let (screen2, _) = build_markdown_screen(md, opts2, &mut sink2);
    let mut toc2 = Vec::new();
    collect(screen2.root(), &mut toc2, &|n| n.id() == "ae_doc_toc_title");
    assert_eq!(toc2[0].text_value(), "On This Page");
    let mut pickers2 = Vec::new();
    collect(screen2.root(), &mut pickers2, &|n| n.id() == "ae_doc_lang_picker");
    assert_eq!(pickers2.len(), 1);
    assert_eq!(pickers2[0].text_value(), "en");
}

#[test]
fn test_doc_chrome_search_index_url_replaces_the_lang_query() {
    // A static build names the locale's own index file: a static host ignores `?lang=`.
    let chrome = crate::doc_shell::DocChrome {
        locale: "es".to_string(),
        search_index_url: Some("/es/docs/search_index.json".to_string()),
        ..Default::default()
    };
    let manifest: DocsManifest = serde_json::from_str(
        r#"{"categories":[{"category":"A","items":[
                {"title":"Cur","file":"current.md","slug":"current","route":"/docs/current"}]}]}"#,
    )
    .unwrap();
    let mut sink = DiagnosticSink::new();
    let opts = ScreenBuildOptions {
        current_file: Some("current.md"),
        current_route: Some("/docs/current"),
        docs_manifest: Some(&manifest),
        chrome: Some(&chrome),
        ..Default::default()
    };
    let (screen, _) = build_markdown_screen("# Inicio\n\nHola.\n", opts, &mut sink);
    let fetch_urls: Vec<String> =
        screen.resources().iter().map(|r| r.fetch_url().to_string()).collect();
    assert_eq!(fetch_urls, vec!["/es/docs/search_index.json".to_string()]);
}

#[test]
fn test_docs_manifest_for_locale_prefers_translated_metadata() {
    let base = std::env::var("TEST_TMPDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir())
        .join(format!("aether_md_locale_manifest_{}", std::process::id()));
    let es_dir = base.join("es");
    std::fs::create_dir_all(&es_dir).unwrap();
    std::fs::write(base.join("index.md"), "---\ntitle: Home\n---\n# Home\n## Intro\n").unwrap();
    std::fs::write(base.join("other.md"), "---\ntitle: Other\n---\n# Other\n").unwrap();
    std::fs::write(es_dir.join("index.md"), "---\ntitle: Inicio\n---\n# Inicio\n## Introducción\n")
        .unwrap();
    let mount = serde_json::json!({"route": "/docs", "navigation": [
        {"category": "Start", "items": ["index.md", "other.md"]}]});

    let en = build_docs_manifest_for_mount(&mount, &base, "App");
    let es = build_docs_manifest_for_locale(&mount, &base, "App", Some("es"));
    assert_eq!(en.categories[0].items[0].title, "Home");
    assert_eq!(es.categories[0].items[0].title, "Inicio");
    assert_eq!(es.categories[0].items[0].route, "/docs");
    // Untranslated pages fall back to the default-locale metadata.
    assert_eq!(es.categories[0].items[1].title, "Other");
    assert!(es.search_index.iter().any(|row| row.title == "Introducción"));
    // The locale subdirectory itself is never indexed as a page.
    assert_eq!(es.categories.len(), 1);
    // Path-traversal-shaped tags never resolve.
    assert!(localized_doc_path(&base, "../es", "index.md").is_none());
    assert!(localized_doc_path(&base, "es", "../index.md").is_none());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn test_docs_manifest_localizes_mount_labels_through_catalog_keys() {
    let base = std::env::var("TEST_TMPDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir())
        .join(format!("aether_md_mount_labels_{}", std::process::id()));
    std::fs::create_dir_all(&base).unwrap();
    std::fs::write(base.join("index.md"), "---\ntitle: Home\n---\n# Home\n").unwrap();
    std::fs::write(base.join("extra.md"), "---\ntitle: Extra\n---\n# Extra\n").unwrap();
    let mount = serde_json::json!({
        "dir": "docs", "route": "/docs", "product_name": "Aether",
        "title": "Developer Docs", "docs_label": "Docs",
        "navigation": [
            // Explicit key: rewording the default-locale title keeps translations attached.
            {"category": "Getting Started", "key": "docs.nav.start", "items": ["index.md"]},
            // Derived key: `docs.nav.<slug>`; untranslated here, so it keeps its text.
            {"category": "Reference Material", "items": []}
        ]
    });
    assert_eq!(
        docs_mount_label_keys(&mount).iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(),
        vec![
            "docs.title",
            "docs.label",
            "docs.exit_label",
            "docs.nav.start",
            "docs.nav.reference_material",
            "docs.nav.additional_resources",
        ]
    );
    let es_catalog = |key: &str| -> Option<String> {
        match key {
            "docs.title" => Some("Documentación para desarrolladores".into()),
            "docs.label" => Some("Documentación".into()),
            "docs.exit_label" => Some("Volver a Aether".into()),
            "docs.nav.start" => Some("Primeros pasos".into()),
            "docs.nav.additional_resources" => Some("Recursos adicionales".into()),
            _ => None,
        }
    };
    let es = build_docs_manifest_localized(&mount, &base, "App", Some("es"), &es_catalog);
    assert_eq!(es.docs_title, "Documentación para desarrolladores");
    assert_eq!(es.title, "Aether Documentación para desarrolladores");
    assert_eq!(es.docs_label, "Documentación");
    assert_eq!(es.exit_label, "Volver a Aether");
    let cats: Vec<&str> = es.categories.iter().map(|c| c.category.as_str()).collect();
    // `Reference Material` has no items, so it is not listed; `extra.md` is unlisted.
    assert_eq!(cats, vec!["Primeros pasos", "Recursos adicionales"]);
    assert!(es.search_index.iter().any(|row| row.category == "Primeros pasos"));

    // Without catalog answers every label keeps its configured text.
    let en = build_docs_manifest_for_locale(&mount, &base, "App", None);
    assert_eq!(en.docs_title, "Developer Docs");
    assert_eq!(en.docs_label, "Docs");
    assert_eq!(en.exit_label, "Back to Aether");
    assert_eq!(en.categories[0].category, "Getting Started");
    assert_eq!(en.categories[1].category, ADDITIONAL_RESOURCES_CATEGORY);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn test_heading_spacing_and_redundant_hr_suppression() {
    let md = "# Title\n\n## First Section\n\nIntro paragraph.\n\n---\n\n## Second Section\n\n### Immediate Subheading\n\nBody paragraph.\n\n### Later Subheading\n\n---\n\nStandalone rule after paragraph.\n";
    let nodes = convert_markdown_to_uinodes(md, "/docs");

    // First child is `## First Section` (since `# Title` is hoisted into meta.title).
    // Because it is the first child, its top margin is unset (0).
    let first_h2 = &nodes[0];
    assert_eq!(first_h2.semantic_tag(), SemanticTag::H2);
    assert!(!first_h2.layout_style().margin().has_top());
    assert_eq!(first_h2.layout_style().padding().bottom().dp(), SPACE_SM);
    assert_eq!(first_h2.layout_style().border_sides().bottom().width(), 1.0);

    // The `---` before `## Second Section` was suppressed, so `nodes[2]` is `## Second
    // Section`.
    let second_h2 = &nodes[2];
    assert_eq!(second_h2.semantic_tag(), SemanticTag::H2);
    assert_eq!(second_h2.layout_style().margin().top().dp(), SPACE_LG);

    // `### Immediate Subheading` immediately follows `## Second Section`, so its top margin is
    // unset (0).
    let immediate_h3 = &nodes[3];
    assert_eq!(immediate_h3.semantic_tag(), SemanticTag::H3);
    assert!(!immediate_h3.layout_style().margin().has_top());

    // `### Later Subheading` follows a paragraph, so its top margin is SPACE_SM (8dp).
    let later_h3 = &nodes[5];
    assert_eq!(later_h3.semantic_tag(), SemanticTag::H3);
    assert_eq!(later_h3.layout_style().margin().top().dp(), SPACE_SM);

    // The standalone `---` followed by a paragraph is preserved as `SemanticTag::Hr`.
    assert_eq!(nodes[6].semantic_tag(), SemanticTag::Hr);
}

#[test]
fn test_doc_top_nav_brand_logo_and_title_vs_text_fallback() {
    fn find_node_by_id<'a>(
        node: layout_rust_proto::UINodeView<'a>,
        target_id: &str,
    ) -> Option<layout_rust_proto::UINodeView<'a>> {
        if node.id() == target_id {
            return Some(node);
        }
        for child in node.children().iter() {
            if let Some(found) = find_node_by_id(child, target_id) {
                return Some(found);
            }
        }
        None
    }

    // 1. When logo and title are absent, `#ae_doc_brand_app` is a text link (`product_name`) and
    //    `#ae_doc_brand_title` is omitted.
    let (fallback_screen, _) = build_markdown_screen_pure_pb(
        "# Welcome\nHello.",
        Some("index.md"),
        Some("/docs"),
        None,
        "Aether",
        &[],
    );
    let fallback_brand =
        find_node_by_id(fallback_screen.root(), "ae_doc_brand_group").expect("brand group present");
    assert_eq!(fallback_brand.children().len(), 1);
    let fallback_app = fallback_brand.children().get(0).unwrap();
    assert_eq!(fallback_app.id(), "ae_doc_brand_app");
    assert_eq!(fallback_app.r#type(), NodeType::Text);
    assert_eq!(fallback_app.text_value(), "Aether");
    assert!(find_node_by_id(fallback_screen.root(), "ae_doc_brand_logo").is_none());
    assert!(find_node_by_id(fallback_screen.root(), "ae_doc_brand_title").is_none());

    // 2. When logo (light + dark) and title are configured on the mount, `#ae_doc_brand_app`
    //    contains `#ae_doc_brand_logo` (`NodeType::Image` with `image_alt = product_name` and
    //    theme-reactive `url` binding) followed by `#ae_doc_brand_sep` and `#ae_doc_brand_title`.
    let mut mounts = vec![serde_json::json!({
        "dir": "docs",
        "route": "/docs",
        "home_route": "/index",
        "product_name": "Aether",
        "title": "Developer Docs"
    })];
    let top_logo = serde_json::json!({
        "light": "/images/aetherux_icon_black.svg",
        "dark": "/images/aetherux_icon_white.svg"
    });
    apply_default_logo_to_mounts(&mut mounts, Some(&top_logo));

    let (branded_screen, _) = build_markdown_screen_pure_pb(
        "# Welcome\nHello.",
        Some("index.md"),
        Some("/docs"),
        None,
        "Aether",
        &mounts,
    );
    let brand_group =
        find_node_by_id(branded_screen.root(), "ae_doc_brand_group").expect("brand group present");
    assert_eq!(brand_group.children().len(), 2);

    let brand_app = brand_group.children().get(0).unwrap();
    assert_eq!(brand_app.id(), "ae_doc_brand_app");
    assert_eq!(brand_app.semantic_tag(), SemanticTag::A);
    assert_eq!(brand_app.url(), "/index");
    assert_eq!(brand_app.a11y_label(), "Aether");

    let logo_node =
        find_node_by_id(branded_screen.root(), "ae_doc_brand_logo").expect("brand logo present");
    assert_eq!(logo_node.r#type(), NodeType::Image);
    assert_eq!(logo_node.semantic_tag(), SemanticTag::Img);
    assert_eq!(logo_node.image_alt(), "Aether");
    assert_eq!(logo_node.layout_style().width().dp(), 24.0);
    assert_eq!(logo_node.layout_style().height().dp(), 24.0);
    assert_eq!(logo_node.state_bindings().len(), 1);
    assert_eq!(
        logo_node.state_bindings().get(0).unwrap().field(),
        layout_rust_proto::BindingField::Url
    );

    let title_node = find_node_by_id(branded_screen.root(), "ae_doc_brand_title")
        .expect("docs title link present");
    assert_eq!(title_node.text_value(), "Developer Docs");
    assert_eq!(title_node.url(), "/docs");

    let theme_toggle = find_node_by_id(branded_screen.root(), "ae_doc_theme_toggle")
        .expect("navbar theme toggle present");
    assert_eq!(theme_toggle.r#type(), NodeType::Button);
    assert_eq!(theme_toggle.children().len(), 2);
    assert_eq!(theme_toggle.children().get(0).unwrap().id(), "ae_doc_theme_icon_moon");
    assert_eq!(theme_toggle.children().get(1).unwrap().id(), "ae_doc_theme_icon_sun");

    let copy_md_btn = find_node_by_id(branded_screen.root(), "ae_doc_copy_md_btn")
        .expect("navbar copy markdown URL button present");
    assert_eq!(copy_md_btn.r#type(), NodeType::Button);
    assert_eq!(copy_md_btn.node_title(), "Copy Markdown URL");
    assert!(branded_screen.initial_state().contains_key("__ae_doc_copied_page_md"));
    let copy_md_icon = copy_md_btn.children().get(0).unwrap();
    assert_eq!(copy_md_icon.svg_element().children().len(), 2);
    assert_eq!(
        copy_md_icon.svg_element().children().get(0).unwrap().r#type(),
        layout_rust_proto::SvgElementType::Path
    );
    let copy_cmd = copy_md_btn.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(copy_cmd.r#type(), CommandType::Clipboard);
    assert_eq!(copy_cmd.clipboard_params().text(), "/docs?format=md");
}

#[test]
fn test_synced_tab_groups_share_state_key_and_syntax_highlight_runs() {
    let md = "# Guide\n\n## First\n\n=== \"JSX\"\n\n```jsx\nconst count = 42;\n```\n\n=== \"Kotlin\"\n\n```kotlin\nval count = 42\n```\n\n## Second\n\n=== \"JSX\"\n\n```jsx\nreturn <Box />;\n```\n\n=== \"Kotlin\"\n\n```kotlin\nBox()\n```\n";
    let (screen, title) =
        build_markdown_screen_pure_pb(md, Some("guide.md"), Some("/docs"), None, "Aether", &[]);

    // Both tab groups have dialect labels ["JSX", "Kotlin"], so `storage.ae_doc_dialect` is
    // seeded once and shared across groups and pages.
    assert!(screen.initial_state().contains_key("storage.ae_doc_dialect"));
    assert!(!screen.initial_state().contains_key("tab_group_0"));
    assert!(!screen.initial_state().contains_key("tab_group_1"));
    assert!(screen.initial_state().contains_key("__ae_doc_active_section"));
    assert_eq!(title, "Guide");

    // Verify syntax highlighting StyledRuns on `ae_tab_pre_0_0`
    fn find_by_id<'a>(
        node: layout_rust_proto::UINodeView<'a>,
        target_id: &str,
    ) -> Option<layout_rust_proto::UINodeView<'a>> {
        if node.id() == target_id {
            return Some(node);
        }
        for child in node.children().iter() {
            if let Some(found) = find_by_id(child, target_id) {
                return Some(found);
            }
        }
        None
    }

    let pre0 = find_by_id(screen.root(), "ae_tab_pre_0_0").expect("first tab pre");
    assert!(!pre0.styled_runs().is_empty(), "JSX code block should have syntax StyledRuns");
    assert_eq!(
        pre0.styled_runs().get(0).unwrap().class_selectors().get(0).unwrap(),
        "ae-tok-keyword"
    );

    let h2_first = find_by_id(screen.root(), "first").expect("h2 #first");
    assert!(!h2_first.actions().is_empty(), "h2 should have tap scroll+active_section action");

    // Verify that passing `Some("guide.md")` and `Some("/docs")` resolves the copy-markdown
    // URL to `/docs/guide?format=md`.
    let copy_md_btn = find_by_id(screen.root(), "ae_doc_copy_md_btn").expect("copy md btn");
    let copy_cmd = copy_md_btn.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(copy_cmd.clipboard_params().text(), "/docs/guide?format=md");

    // Verify `format_llms_txt` output formatting
    let manifest = DocsManifest {
        product_name: "AetherUX".to_string(),
        categories: vec![DocCategoryManifest {
            category: "Getting Started".to_string(),
            items: vec![
                DocItemManifest {
                    file: "index.md".to_string(),
                    route: "/docs".to_string(),
                    title: "Overview".to_string(),
                    description: "Declarative Cross-Platform UI Engine".to_string(),
                    ..DocItemManifest::default()
                },
                DocItemManifest {
                    file: "quickstart.md".to_string(),
                    route: "/docs/quickstart".to_string(),
                    title: "Quickstart".to_string(),
                    ..DocItemManifest::default()
                },
            ],
        }],
        search_index: vec![SearchIndexItem {
            title: "Overview".to_string(),
            description: "Declarative Cross-Platform UI Engine".to_string(),
            route: "/docs".to_string(),
            category: "Getting Started".to_string(),
            ..SearchIndexItem::default()
        }],
        ..DocsManifest::default()
    };
    let llms = format_llms_txt(&manifest);
    assert!(llms.contains("# AetherUX Documentation"));
    assert!(llms.contains("## Getting Started"));
    assert!(llms.contains("- [Overview](/docs?format=md): Declarative Cross-Platform UI Engine"));
    assert!(llms.contains("- [Quickstart](/docs/quickstart?format=md)"));

    let llms_es = format_llms_txt_for_locale(&manifest, Some("es"));
    assert!(
        llms_es.contains("- [Overview](/es/docs?format=md): Declarative Cross-Platform UI Engine")
    );
    assert!(llms_es.contains("- [Quickstart](/es/docs/quickstart?format=md)"));
}

#[test]
fn test_props_directive_lowering() {
    let md = r#"
```props
- name: variant
  type: "'solid' | 'outline' | 'ghost'"
  default: "'solid'"
  required: false
  description: Controls the visual elevation and border treatment of the `Button`.

- name: onTap
  type: "(event: TapEvent) => void"
  required: true
  description: >
    Dispatched on pointer release or `Enter` / `Space` activation.
    Supports optimistic state mutations before server acknowledgment.
```
"#;
    let nodes = convert_markdown_to_uinodes(md, "/docs/components");
    assert_eq!(nodes.len(), 1);
    let card = &nodes[0];
    assert!(card.class_selectors().iter().any(|c| c == "ae-doc-props-table"));
    assert_eq!(card.children().len(), 2);

    let row0 = card.children().get(0).unwrap();
    assert!(row0.class_selectors().iter().any(|c| c == "ae-doc-prop-row"));
    let hdr0 = row0.children().get(0).unwrap();
    let left0 = hdr0.children().get(0).unwrap();
    // row0 is not required -> [name, type]
    assert_eq!(left0.children().len(), 2);
    assert_eq!(left0.children().get(0).unwrap().text_value(), "variant");
    assert_eq!(left0.children().get(1).unwrap().text_value(), "'solid' | 'outline' | 'ghost'");
    assert!(!left0.children().get(1).unwrap().styled_runs().is_empty());
    // default badge on right of header
    assert_eq!(hdr0.children().len(), 2);
    assert_eq!(hdr0.children().get(1).unwrap().text_value(), "default: 'solid'");

    // row0 description has inline code `Button` as a child SemanticTag::Code span
    let desc0 = row0.children().get(1).unwrap();
    assert!(desc0.class_selectors().iter().any(|c| c == "ae-doc-prop-desc"));
    assert!(desc0
        .children()
        .iter()
        .any(|c| c.semantic_tag() == SemanticTag::Code && c.text_value() == "Button"));

    let row1 = card.children().get(1).unwrap();
    let hdr1 = row1.children().get(0).unwrap();
    let left1 = hdr1.children().get(0).unwrap();
    // row1 is required -> [name, required_badge, type]
    assert_eq!(left1.children().len(), 3);
    assert_eq!(left1.children().get(0).unwrap().text_value(), "onTap");
    assert_eq!(left1.children().get(1).unwrap().text_value(), "required");
    assert_eq!(left1.children().get(2).unwrap().text_value(), "(event: TapEvent) => void");
    // No default badge on row1
    assert_eq!(hdr1.children().len(), 1);

    // Verify literal block scalar (`description: |`) with nested list & tab group with `props`
    let literal_and_tab_md = r#"
=== "JSX Props"

```props
- name: items
  type: "Array<Item>"
  required: true
  description: |
    Feed items to render:
    - First bullet
    - Second bullet
```

=== "Kotlin"

```kotlin
LazyColumn {}
```
"#;
    let (meta, _) = extract_markdown_metadata(literal_and_tab_md);
    assert!(meta.body_text.contains("items"));
    assert!(meta.body_text.contains("Array<Item>"));
    assert!(meta.body_text.contains("First bullet"));

    let tab_nodes = convert_markdown_to_uinodes(literal_and_tab_md, "/docs/components");
    assert_eq!(tab_nodes.len(), 1);
    let tab_panel_0 = tab_nodes[0].children().get(1).unwrap();
    let tab_prop_row = tab_panel_0.children().get(0).unwrap();
    assert!(tab_prop_row.class_selectors().iter().any(|c| c == "ae-doc-prop-row"));
    // Literal block scalar produces a paragraph + unordered list (2 desc nodes + 1 header row = 3
    // children)
    assert_eq!(tab_prop_row.children().len(), 3);
    assert_eq!(tab_prop_row.children().get(2).unwrap().semantic_tag(), SemanticTag::Ul);
}

#[test]
fn test_collapsible_sidebar_categories_and_prev_next_category_labels() {
    let md = "# Architecture\n\nBody.\n";
    let manifest: DocsManifest = serde_json::from_str(
        r#"{
                "categories": [
                    {
                        "category": "Getting Started",
                        "items": [
                            {"title": "Quickstart", "file": "quickstart.md", "slug": "quickstart", "route": "/docs/quickstart"}
                        ]
                    },
                    {
                        "category": "Core Concepts",
                        "items": [
                            {"title": "Architecture", "file": "architecture.md", "slug": "architecture", "route": "/docs/architecture"},
                            {"title": "Primitives", "file": "primitives.md", "slug": "primitives", "route": "/docs/primitives"}
                        ]
                    }
                ]
            }"#,
    )
    .unwrap();
    let mut sink = DiagnosticSink::new();
    let opts = ScreenBuildOptions {
        current_file: Some("architecture.md"),
        current_route: Some("/docs/architecture"),
        docs_manifest: Some(&manifest),
        ..Default::default()
    };
    let (screen, _) = build_markdown_screen(md, opts, &mut sink);

    // Both category groups are seeded to `true` in initial_state, and `sys.active_route` is
    // seeded to the matched sidebar item route.
    assert!(screen.initial_state().get("__ae_doc_sidebar_group_0").unwrap().bool_value());
    assert!(screen.initial_state().get("__ae_doc_sidebar_group_1").unwrap().bool_value());
    assert_eq!(
        screen.initial_state().get("sys.active_route").unwrap().string_value(),
        "/docs/architecture"
    );

    fn find_by_id<'a>(
        node: layout_rust_proto::UINodeView<'a>,
        target_id: &str,
    ) -> Option<layout_rust_proto::UINodeView<'a>> {
        if node.id() == target_id {
            return Some(node);
        }
        for child in node.children().iter() {
            if let Some(found) = find_by_id(child, target_id) {
                return Some(found);
            }
        }
        None
    }

    // Category header toggles `__ae_doc_sidebar_group_0` and contains chevron SVG with Transform
    // StyleOverride.
    let hdr0 = find_by_id(screen.root(), "ae_sb_d_hdr_0").expect("desktop category header 0");
    assert_eq!(hdr0.a11y_role(), "button");
    assert_eq!(hdr0.a11y_label(), "Getting Started");
    assert!(hdr0.a11y_expanded());
    assert!(hdr0
        .state_bindings()
        .iter()
        .any(|b| b.field() == layout_rust_proto::BindingField::A11YExpanded));
    assert_eq!(
        hdr0.actions().get(0).unwrap().commands().get(0).unwrap().toggle_state_params().key(),
        "__ae_doc_sidebar_group_0"
    );
    let chv0 = find_by_id(screen.root(), "ae_sb_d_chv_0").expect("desktop category chevron 0");
    assert_eq!(chv0.r#type(), NodeType::Svg);
    assert!(chv0.a11y_hidden());
    assert!(chv0
        .style_overrides()
        .iter()
        .any(|o| o.field() == layout_rust_proto::StyleField::Transform));

    // Category nav list binds `conditional_render` to `sys.sidebar_group_0 != false`.
    let nav0 = find_by_id(screen.root(), "ae_sb_d_nav_0").expect("desktop category nav 0");
    assert!(nav0
        .state_bindings()
        .iter()
        .any(|b| b.field() == layout_rust_proto::BindingField::ConditionalRender));

    // Desktop and mobile sidebar links bind Background, Color, and FontWeight style overrides to
    // `state.sys.active_route == "<item.route>"`.
    for link_id in ["ae_sb_d_lnk_1_0", "ae_sb_m_lnk_1_0"] {
        let lnk = find_by_id(screen.root(), link_id).expect(link_id);
        assert!(
            lnk.class_selectors().iter().any(|c| c.to_str() == Ok("ae-doc-sidebar-link")),
            "{link_id} should carry .ae-doc-sidebar-link so long titles wrap and expand vertically"
        );
        let fields: Vec<layout_rust_proto::StyleField> =
            lnk.style_overrides().iter().map(|o| o.field()).collect();
        assert_eq!(
            fields,
            vec![
                layout_rust_proto::StyleField::Background,
                layout_rust_proto::StyleField::Color,
                layout_rust_proto::StyleField::FontWeight,
            ],
            "unexpected style overrides on {link_id}"
        );
    }

    // Prev card shows previous category ("Getting Started") and Next card shows next category
    // ("Core Concepts").
    let prev_lbl = find_by_id(screen.root(), "ae_doc_prev_label").expect("prev label");
    assert_eq!(prev_lbl.text_value(), "◀ Previous · Getting Started");
    let next_lbl = find_by_id(screen.root(), "ae_doc_next_label").expect("next label");
    assert_eq!(next_lbl.text_value(), "Core Concepts · Next ▶");
}

#[test]
fn test_search_index_section_snippets_and_modal_template() {
    let md = r#"---
title: "State & Reactivity"
description: "Fine-grained reactive state management across Web, Android, and iOS."
---

# State & Reactivity

## Derived State

> [!NOTE]
> Derived state recomputes automatically whenever upstream keys change.

```tsx
const doubled = count * 2;
```

### Batch Updates

Group multiple `setState` mutations into a single atomic commit.

#### Microtask Coalescing

Coalesces synchronous writes within the same frame.

## Empty H2 Parent

### Nested H3 Child

This H3 snippet is inherited by the parent H2 when H2 has no direct prose.
"#;
    let (meta, _) = extract_markdown_metadata(md);
    assert_eq!(meta.headings.len(), 4);
    assert_eq!(meta.section_snippets.len(), 4);
    assert_eq!(
        meta.section_snippets[0].0,
        "Derived state recomputes automatically whenever upstream keys change."
    );
    assert!(meta.section_snippets[0].1.contains("doubled"));
    assert_eq!(
        meta.section_snippets[1].0,
        "Group multiple \u{2066}setState\u{2069} mutations into a single atomic commit. Coalesces synchronous writes within the same frame."
    );
    assert!(
        meta.section_snippets[1].1.contains("Microtask Coalescing"),
        "H4 subheading text should be indexed in enclosing H3 keywords"
    );
    assert_eq!(
        meta.section_snippets[2].0,
        "This H3 snippet is inherited by the parent H2 when H2 has no direct prose."
    );

    let mut rows = Vec::new();
    push_search_rows(&mut rows, &meta, "/docs/state", "State and Navigation");
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0].route, "/docs/state");
    assert!(!rows[0].is_section);
    assert_eq!(
        rows[0].description,
        "Fine-grained reactive state management across Web, Android, and iOS."
    );

    assert_eq!(rows[1].route, "/docs/state#derived-state");
    assert!(rows[1].is_section);
    assert_eq!(rows[1].display_title, "§ Derived State");
    assert_eq!(rows[1].display_category, "State and Navigation > State & Reactivity");
    assert_eq!(
        rows[1].description,
        "Derived state recomputes automatically whenever upstream keys change."
    );
    assert!(rows[1].keywords.contains("doubled"));

    assert_eq!(rows[2].route, "/docs/state#batch-updates");
    assert_eq!(
        rows[2].description,
        "Group multiple \u{2066}setState\u{2069} mutations into a single atomic commit. Coalesces synchronous writes within the same frame."
    );
    assert!(rows[2].keywords.contains("microtask coalescing"));
}

#[test]
fn test_dart_syntax_highlighting_and_three_tab_sync() {
    use protobuf::Serialize;

    let md = r#"---
title: "Dart Tabs"
---

=== "JSX"
    ```tsx
    export default function Counter() { return <button>Tap</button>; }
    ```

=== "Kotlin"
    ```kotlin
    @Composable fun Counter() { Button(onClick = {}) { Text("Tap") } }
    ```

=== "Dart"
    ```dart
    @Screen(title: 'Counter')
    class Counter extends StatefulWidget {
      final int initialCount;
      const Counter({required this.initialCount});
      @override
      State<Counter> createState() => _CounterState();
    }
    ```

=== "JSX"
    ```tsx
    export default function Second() { return <div />; }
    ```

=== "Kotlin"
    ```kotlin
    @Composable fun Second() { Box {} }
    ```

=== "Dart"
    ```dart
    class Second extends StatelessWidget {
      @override
      Widget build(BuildContext context) { return const SizedBox(); }
    }
    ```
"#;
    let (screen, _) = build_markdown_screen_pure_pb(
        md,
        Some("dart_tabs.md"),
        Some("/docs/dart_tabs"),
        None,
        "AetherUX",
        &[],
    );
    let pb_bytes = screen.serialize().expect("serialize");
    let registry = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();
    let artifacts = aether_web_ssr::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/docs/dart_tabs",
        "/_aether/styles.css",
        "global_hash",
        "{}",
        false,
        &registry,
    )
    .expect("transcode");
    let html = &artifacts.shell_root_html;
    assert!(html.contains("language-dart"), "HTML should contain language-dart pre block");
    assert!(html.contains("ae-tok-keyword"), "Dart keywords should be highlighted");
    assert!(html.contains("ae-tok-type"), "Dart types should be highlighted");
}

#[test]
fn test_multiline_table_continuation_rows_coalesce_into_gfm_table() {
    let md = r#"# AI Code Generation

| Mode           | Input             | Recommended       | When to Use         |
:                :                   : Dialect           :                     :
| :------------- | :---------------- | :---------------- | :------------------ |
| **1.           | Text prompt or    | Unstyled Aether   | Generating          |
: Prompt-to-UI** : functional spec   : JSX (`.tsx`)      : interactive forms   :
:                :                   :                   : on `http\://localhost\:8080` with `[a|b]`. :
"#;
    let nodes = convert_markdown_to_uinodes(md, "/docs");
    let tables = find_all(&nodes, |n| n.semantic_tag() == SemanticTag::Table);
    assert_eq!(tables.len(), 1, "multiline table must lower to a SemanticTag::Table");
    let cells = find_all(&nodes, |n| {
        n.semantic_tag() == SemanticTag::Th || n.semantic_tag() == SemanticTag::Td
    });
    assert_eq!(cells.len(), 8, "expected 4 header cells and 4 body cells");
    fn collect_text(n: layout_rust_proto::UINodeView<'_>) -> String {
        let mut s = n.text_value().to_string();
        for child in n.children() {
            s.push_str(&collect_text(child));
        }
        s
    }
    let texts: Vec<String> = cells.iter().map(|c| collect_text(c.as_view())).collect();
    assert_eq!(texts[2], "Recommended Dialect");
    assert!(
        texts[7].contains("http://localhost:8080") && texts[7].contains(r"[a\|b]"),
        "expected unescaped colons and escaped pipes inside table cells, got: {:?}",
        texts[7]
    );
}

#[test]
fn test_persistent_use_storage_doc_dialect_and_non_dialect_tab_keys() {
    let md = r#"# Quickstart

=== "Compose"

```kotlin
@Composable fun Screen() { Text("Hi") }
```

=== "SwiftUI"

```swift
struct Screen: View { var body: some View { Text("Hi") } }
```

=== "JSX"

```tsx
export default function Screen() { return <Text>Hi</Text>; }
```

=== "Flutter"

```dart
class Screen extends StatelessWidget { @override Widget build(BuildContext c) => const Text('Hi'); }
```

## Host Embedding

=== "Android"

```kotlin
AetherHost()
```

=== "iOS"

```swift
AetherHost()
```

=== "Windows"

```csharp
AetherHost();
```

=== "Flutter"

```dart
AetherHost()
```
"#;
    let (screen, _) = build_markdown_screen_pure_pb(
        md,
        Some("quickstart.md"),
        Some("/docs/quickstart"),
        None,
        "AetherUX",
        &[],
    );

    let dialect_init = screen
        .initial_state()
        .get("storage.ae_doc_dialect")
        .expect("storage.ae_doc_dialect must be seeded");
    assert_eq!(dialect_init.string_value(), "Compose");

    // Non-dialect host embedding tab group must use its own deterministic storage.ae_doc_tab_<hash>
    // key (not `storage.ae_doc_dialect`) even though one of its labels is "Flutter".
    let non_dialect_keys: Vec<String> = screen
        .initial_state()
        .iter()
        .filter_map(|(k, _)| {
            let ks = k.to_str().ok()?;
            ks.starts_with("storage.ae_doc_tab_").then(|| ks.to_string())
        })
        .collect();
    assert_eq!(non_dialect_keys.len(), 1, "expected 1 non-dialect storage.ae_doc_tab_* key");
    assert_eq!(
        screen.initial_state().get(non_dialect_keys[0].as_str()).unwrap().string_value(),
        "Android"
    );

    // Tab 0 ("Compose") conditional_render AST must negate the sibling tabs ("!_") so an
    // out-of-group persisted value like "Markdown" (from i18n.md) safely falls back to tab 0.
    fn find_by_id<'a>(
        node: layout_rust_proto::UINodeView<'a>,
        target_id: &str,
    ) -> Option<layout_rust_proto::UINodeView<'a>> {
        if node.id() == target_id {
            return Some(node);
        }
        for child in node.children().iter() {
            if let Some(found) = find_by_id(child, target_id) {
                return Some(found);
            }
        }
        None
    }

    let panel_0 = find_by_id(screen.root(), "ae_tab_panel_0_0").expect("panel 0");
    let cond_0 = panel_0
        .state_bindings()
        .iter()
        .find(|b| b.field() == layout_rust_proto::BindingField::ConditionalRender)
        .expect("panel 0 conditional_render");
    assert_eq!(cond_0.ast().call_expr().function(), "!_");
}

#[test]
fn test_swift_code_blocks_emit_syntax_highlight_runs_in_ssr() {
    use protobuf::Serialize;
    let md = r#"# SwiftUI Guide

=== "Compose"

```kotlin
@Composable fun Counter() {}
```

=== "SwiftUI"

```swift
import SwiftUI

struct CounterScreen: View {
  @State private var count: Int = 0
  func increment() -> Void { count += 1 }
  var body: some View {
    let spacing: CGFloat = 12
    VStack(spacing: spacing) { Text("Count: \(count)") }
  }
}
```
"#;
    let (screen, _) = build_markdown_screen_pure_pb(
        md,
        Some("swift_tabs.md"),
        Some("/docs/swift_tabs"),
        None,
        "AetherUX",
        &[],
    );
    let pb_bytes = screen.serialize().expect("serialize");
    let registry = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();
    let artifacts = aether_web_ssr::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/docs/swift_tabs",
        "/_aether/styles.css",
        "global_hash",
        "{}",
        false,
        &registry,
    )
    .expect("transcode");
    let html = &artifacts.shell_root_html;
    assert!(html.contains("language-swift"), "HTML should contain language-swift pre block");
    assert!(html.contains("ae-tok-keyword"), "Swift keywords should be highlighted");
    assert!(html.contains("ae-tok-type"), "Swift types should be highlighted");
}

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

//! Bound and attributed text.

use super::*;

#[test]
fn test_bound_text_styled_runs_emitted_with_ae_runs_attribute() {
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("bound_runs_screen");

    let mut root = layout_rust_proto::UINode::new();
    root.set_id("bound_txt");
    root.set_type(layout_rust_proto::NodeType::Text);
    root.set_text_value("Fallback");

    let mut binding = layout_rust_proto::StateBinding::new();
    binding.set_key("text");
    let mut ident = expr_rust_proto::expr::Ident::new();
    ident.set_name("headline");
    let mut expr = expr_rust_proto::Expr::new();
    expr.set_ident_expr(ident);
    binding.set_ast(expr);
    root.state_bindings_mut().push(binding);

    // Run 0: splits an emoji surrogate pair ("😀" at UTF-16 0..2) at index 1 -> snaps outward
    // to 0..2.
    let mut run0 = layout_rust_proto::StyledRun::new();
    run0.set_start_index(1);
    run0.set_length(1);
    run0.set_weight(700);
    root.styled_runs_mut().push(run0);

    // Run 1: length 0 means run-to-end from index 3.
    let mut run1 = layout_rust_proto::StyledRun::new();
    run1.set_start_index(3);
    run1.set_length(0);
    run1.set_italic(true);
    root.styled_runs_mut().push(run1);

    screen.set_root(root);

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let art = transcode_upb_screen_direct(
        &screen,
        "/bound-runs",
        "/_aether/styles/aether.css",
        "hash",
        r#"{"headline":"😀 Hi"}"#,
        true,
        &frozen,
    )
    .unwrap();

    assert!(
        art.shell_root_html.contains("ae-runs=\""),
        "Bound text with styled_runs should emit ae-runs attribute: {}",
        art.shell_root_html
    );
    assert!(
        art.shell_root_html.contains("<strong>😀</strong>"),
        "Surrogate-split run should snap outward around emoji: {}",
        art.shell_root_html
    );
    assert!(
        art.shell_root_html.contains("<em>Hi</em>"),
        "Run with length 0 should style to end of bound text: {}",
        art.shell_root_html
    );
}

#[test]
fn attributed_binding_renders_runs_and_marks_the_element() {
    use layout_rust_proto::{NodeType, UINode};
    let mut p = UINode::new();
    p.set_id("p");
    p.set_type(NodeType::Text);
    bind(&mut p, ATTR_ATTRIBUTED, ident_expr("msg"));
    let state = serde_json::json!({"msg": {
        "t": "Hi @sam <b> :w:",
        "r": [
            {"s": 3, "l": 4, "color": "var(--brand)", "cmd": "open_sam", "weight": 700},
            {"s": 8, "l": 3, "link": "javascript:alert(1)", "underline": true},
            {"s": 12, "l": 3, "att": {"src": "https://i/w.png", "w": 16, "h": 16, "alt": "w"}},
            {"s": 0, "l": 2, "sem": "em", "family": "Custom Sans\"><x", "strike": false}
        ]
    }});
    let art = render_with_state(p, &state.to_string());
    let html = &art.shell_root_html;
    assert!(html.contains(" ae-attributed=\""), "{html}");
    assert!(html.contains("<!--ae-attr:p:msg:attributed:e_"), "{html}");
    assert!(!html.contains("ae-attributed-partial"), "{html}");
    assert!(
        html.contains("<em style=\"font-family: &#39;Custom Sansx&#39;, sans-serif\">Hi</em> "),
        "{html}"
    );
    assert!(
            html.contains(
                "<span style=\"color: var(--brand); font-weight: 700\" role=\"link\" tabindex=\"0\" ae-cmdref=\"&quot;open_sam&quot;\">@sam</span>"
            ),
            "{html}"
        );
    // Untrusted text is escaped; an unsafe link is neutralised.
    assert!(html.contains("&lt;b&gt;</a>"), "{html}");
    assert!(!html.contains("javascript:"), "{html}");
    assert!(
        html.contains("<img src=\"https://i/w.png\" width=\"16\" height=\"16\" alt=\"w\""),
        "{html}"
    );
    assert!(!html.contains('\u{FFFC}'), "{html}");
}

#[test]
fn attributed_binding_reads_values_as_native_bindings_deliver_them() {
    use layout_rust_proto::{NodeType, UINode};
    let render = |state: serde_json::Value| {
        let mut p = UINode::new();
        p.set_id("p");
        p.set_type(NodeType::Text);
        bind(&mut p, ATTR_ATTRIBUTED, ident_expr("msg"));
        render_with_state(p, &state.to_string()).shell_root_html
    };
    // An object held as JSON text, a number and a plain string.
    let html =
        render(serde_json::json!({"msg": "{\"t\":\"ab\",\"r\":[{\"s\":1,\"weight\":700}]}"}));
    assert!(html.contains(">a<span style=\"font-weight: 700\">b</span></span>"), "{html}");
    assert!(render(serde_json::json!({"msg": 42})).contains(">42</span>"));
    assert!(render(serde_json::json!({"msg": "<hi>"})).contains(">&lt;hi&gt;</span>"));
}

/// The markup cases of the shared attributed-string vectors (the web runtime's
/// attributed_spec.ts renders the same DOM).
#[test]
fn attributed_vectors_render_their_markup() {
    let path = crate::locate_shared_testdata("attributed_run_vectors.json");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("vectors read"))
            .expect("vectors parse");
    let mut checked = 0;
    for case in doc["cases"].as_array().expect("cases") {
        let Some(want) = case.get("html").and_then(|h| h.as_str()) else { continue };
        let laid = aether_common::attributed::layout_attributed(&case["input"]);
        assert_eq!(attributed_html(&laid), want, "{}", case["name"]);
        checked += 1;
    }
    assert!(checked >= 8, "only {checked} markup cases");
}

/// A value the SSR evaluator cannot compute in full (a call) is flagged for the
/// runtime to render at boot.
#[test]
fn attributed_binding_with_a_call_is_left_to_the_runtime() {
    use layout_rust_proto::{NodeType, UINode};
    let mut p = UINode::new();
    p.set_id("p");
    p.set_type(NodeType::Text);
    let mut call = expr_rust_proto::Expr::new();
    call.call_expr_mut().set_function("_+_");
    call.call_expr_mut().args_mut().push(ident_expr("a"));
    call.call_expr_mut().args_mut().push(ident_expr("b"));
    bind(&mut p, ATTR_ATTRIBUTED, call);
    let html = render_with_state(p, r#"{"a":[],"b":[]}"#).shell_root_html;
    assert!(html.contains(" ae-attributed-partial"), "{html}");
}

#[test]
fn attributed_html_matches_the_runtime_markup() {
    // Pinned markup the web runtime's renderAttributed must reproduce.
    let laid = aether_common::attributed::layout_attributed(&serde_json::json!({
        "t": "a b c",
        "r": [
            {"s": 0, "l": 1, "bg": "#ff0", "bgRadius": 2, "size": 12.5, "italic": true,
             "decoStyle": "wavy", "underline": true, "strike": true, "tracking": 0.5, "mono": true},
            {"s": 2, "l": 1, "link": "https://e.com", "cmd": ["a", "b"]}
        ]
    }));
    assert_eq!(
            attributed_html(&laid),
            concat!(
                "<span style=\"background-color: #ff0; border-radius: 2px; ",
                "-webkit-box-decoration-break: clone; box-decoration-break: clone; ",
                "font-size: 12.5px; font-style: italic; text-decoration-line: underline line-through; ",
                "text-decoration-style: wavy; font-family: monospace; letter-spacing: 0.5px\">a</span> ",
                "<a href=\"https://e.com\" ae-cmdref=\"[&quot;a&quot;,&quot;b&quot;]\">b</a> c"
            )
        );
}

#[test]
fn static_color_keeps_its_var_fallback() {
    let cv = aether_style_kv::parse_color_value("var(--brand, #ff0000)").unwrap();
    assert_eq!(format_color_value(&cv.as_view()).unwrap(), "var(--brand, #ff0000)");
    let chain = aether_style_kv::parse_color_value("var(--color-a, var(--b, #00ff00))").unwrap();
    assert_eq!(format_color_value(&chain.as_view()).unwrap(), "var(--color-a, var(--b, #00ff00))");
    let plain = aether_style_kv::parse_color_value("var(--brand)").unwrap();
    assert_eq!(format_color_value(&plain.as_view()).unwrap(), "var(--brand)");
}

/// A list row's colour and run bindings reach the row template as `ae-attr` slots, which
/// the row patcher (range_patching.ts) re-applies to every row, prerendered or not, when the
/// state they read changes.
#[test]
fn list_row_style_and_run_bindings_are_template_slots() {
    use layout_rust_proto::{NodeType, RepeaterInfo, StyledRun, UINode};
    let mut row = UINode::new();
    row.set_id("row_txt");
    row.set_type(NodeType::Text);
    bind(&mut row, "text", ident_expr("item.title"));
    bind(&mut row, "color", ident_expr("tint"));
    let mut run = StyledRun::new();
    run.set_start_index(0);
    run.set_length(0);
    run.set_binding_id("0");
    row.styled_runs_mut().push(run);
    bind(&mut row, "run:0:color", ident_expr("accent"));
    let mut list = UINode::new();
    list.set_id("list");
    list.set_type(NodeType::Each);
    let mut repeater = RepeaterInfo::new();
    repeater.set_items_state_key("state.rows");
    repeater.set_item_variable_name("item");
    list.set_repeater(repeater);
    list.children_mut().push(row);
    let art = render_with_state(
        list,
        r##"{"rows":[{"title":"a"},{"title":"b"}],"tint":"#111111","accent":"#222222"}"##,
    );
    let html = &art.shell_root_html;
    let template = html.split("</template>").next().expect("a row template");
    assert!(template.contains(":tint:style.color:"), "{html}");
    assert!(template.contains(":accent:run.0.color:"), "{html}");
    // Prerendered rows show the first frame's values.
    assert!(html.matches("color: #222222").count() >= 2, "{html}");
}

/// Each prerendered row lays out its own item's attributed value, and the row
/// template carries the `attributed` slot the row patcher re-renders from.
#[test]
fn list_rows_render_their_own_attributed_values() {
    use layout_rust_proto::{NodeType, RepeaterInfo, UINode};
    let mut row = UINode::new();
    row.set_id("row_txt");
    row.set_type(NodeType::Text);
    bind(&mut row, ATTR_ATTRIBUTED, ident_expr("item.msg"));
    let mut list = UINode::new();
    list.set_id("list");
    list.set_type(NodeType::Each);
    let mut repeater = RepeaterInfo::new();
    repeater.set_items_state_key("state.rows");
    repeater.set_item_variable_name("item");
    list.set_repeater(repeater);
    list.children_mut().push(row);
    let rows: Vec<serde_json::Value> = (0..30)
            .map(|i| serde_json::json!({"msg": {"t": format!("row{i}"), "r": [{"s": 0, "l": 3, "weight": 100 + i}]}}))
            .collect();
    let art = render_with_state(list, &serde_json::json!({"rows": rows}).to_string());
    let html = &art.shell_root_html;
    let template = html.split("</template>").next().expect("a row template");
    assert!(template.contains(":sys.theme:attributed:"), "{html}");
    for i in [0, 1, 29] {
        let want = format!("<span style=\"font-weight: {}\">row</span>{i}", 100 + i);
        assert!(html.contains(&want), "row {i}: {html}");
    }
}

#[test]
fn run_font_family_css_quotes_names_and_falls_back_to_sans() {
    assert_eq!(run_font_family_css(""), None);
    assert_eq!(run_font_family_css("Custom Sans").as_deref(), Some("'Custom Sans', sans-serif"));
    assert_eq!(
        run_font_family_css("\"Roboto Mono\", Monospace").as_deref(),
        Some("'Roboto Mono', monospace")
    );
    assert_eq!(run_font_family_css("mono").as_deref(), Some("monospace"));
    // Nothing that could close the declaration survives.
    assert_eq!(
        run_font_family_css("x'; color: red; }").as_deref(),
        Some("'x color red', sans-serif")
    );
}

#[test]
fn styled_runs_render_letter_spacing_family_and_run_bindings() {
    use layout_rust_proto::{NodeType, StyledRun, UINode};
    let mut p = UINode::new();
    p.set_id("p");
    p.set_type(NodeType::Text);
    p.set_text_value("hello world \u{FFFC}");
    let mut tracked = StyledRun::new();
    tracked.set_start_index(0);
    tracked.set_length(5);
    tracked.set_letter_spacing(1.5);
    tracked.set_font_family("Custom Sans");
    p.styled_runs_mut().push(tracked);
    let mut bound = StyledRun::new();
    bound.set_start_index(6);
    bound.set_length(5);
    bound.set_binding_id("3");
    p.styled_runs_mut().push(bound);
    let mut image = StyledRun::new();
    image.set_start_index(12);
    image.set_length(1);
    image.set_binding_id("4");
    image.attachment_mut().set_url("https://example.com/old.png");
    p.styled_runs_mut().push(image);
    bind(&mut p, "run:3:color", ident_expr("accent"));
    bind(&mut p, "run:3:fontSize", ident_expr("size"));
    bind(&mut p, "run:4:attachmentUrl", ident_expr("avatar"));
    // Not a run of this node: no element carries id 9.
    bind(&mut p, "run:9:color", ident_expr("accent"));

    let art = render_with_state(
        p,
        r##"{"accent":"#ff0000","size":18,"avatar":"https://example.com/new.png"}"##,
    );
    let html = &art.shell_root_html;
    assert!(
            html.contains(
                "<span style=\"letter-spacing: 1.5px; font-family: &#39;Custom Sans&#39;, sans-serif\">hello</span>"
            ) || html.contains(
                "<span style=\"letter-spacing: 1.5px; font-family: 'Custom Sans', sans-serif\">hello</span>"
            ),
            "{html}"
        );
    assert!(
        html.contains(
            "<span style=\"font-size: 18px; color: #ff0000\" data-ae-run=\"3\">world</span>"
        ) || html.contains(
            "<span style=\"color: #ff0000; font-size: 18px\" data-ae-run=\"3\">world</span>"
        ),
        "{html}"
    );
    assert!(html.contains("src=\"https://example.com/new.png\""), "{html}");
    assert!(!html.contains("old.png"), "{html}");
    assert!(html.contains("data-ae-run=\"4\""), "{html}");
    // Each reactive binding re-applies through an `ae-attr` comment before the element.
    for spec in ["run.3.color", "run.3.fontSize", "run.4.attachmentUrl"] {
        assert!(html.contains(&format!(":{spec}:")), "{spec}: {html}");
    }

    // Unset or unsafe values leave the run inheriting the node's.
    let mut q = UINode::new();
    q.set_id("q");
    q.set_type(NodeType::Text);
    q.set_text_value("abc");
    let mut run = StyledRun::new();
    run.set_start_index(0);
    run.set_length(3);
    run.set_binding_id("0");
    q.styled_runs_mut().push(run);
    bind(&mut q, "run:0:color", ident_expr("accent"));
    bind(&mut q, "run:0:fontSize", ident_expr("size"));
    let art = render_with_state(q, r#"{"accent":"red; background: url(x)","size":"big"}"#);
    let html = &art.shell_root_html;
    assert!(!html.contains("background"), "{html}");
    assert!(html.contains("<span data-ae-run=\"0\">abc</span>"), "{html}");
}

#[test]
fn bound_runs_json_carries_attachments_and_binding_ids() {
    use layout_rust_proto::{NodeType, StyledRun, UINode};
    let mut p = UINode::new();
    p.set_id("p");
    p.set_type(NodeType::Text);
    bind(&mut p, "text", ident_expr("title"));
    let mut image = StyledRun::new();
    image.set_start_index(0);
    image.set_length(1);
    image.set_binding_id("1");
    image.attachment_mut().set_url("javascript:alert(1)");
    image.attachment_mut().width_mut().set_dp(16.0);
    p.styled_runs_mut().push(image);
    bind(&mut p, "run:1:attachmentUrl", ident_expr("avatar"));
    let art = render_with_state(p, r#"{"title":"\uFFFC hi","avatar":"https://example.com/a.png"}"#);
    let html = &art.shell_root_html;
    assert!(
        html.contains("&quot;i&quot;:{&quot;u&quot;:&quot;https://example.com/a.png&quot;"),
        "{html}"
    );
    assert!(html.contains("&quot;w&quot;:16.0"), "{html}");
    assert!(html.contains("&quot;r&quot;:&quot;1&quot;"), "{html}");
    assert!(html.contains("<img src=\"https://example.com/a.png\""), "{html}");
}

#[test]
fn bound_truncation_text_renders_and_ships_the_indicator() {
    use layout_rust_proto::{NodeType, StyledRun, TextTruncation, UINode};
    let mut p = UINode::new();
    p.set_id("p");
    p.set_type(NodeType::Text);
    p.set_text_value("A long description that will not fit");
    {
        let mut ts = p.layout_style_mut();
        let mut ts = ts.text_style_mut();
        ts.set_max_lines(2);
        ts.set_truncation(TextTruncation::EndAtWord);
    }
    let mut indicator = p.truncation_indicator_mut();
    let mut run = StyledRun::new();
    run.set_start_index(0);
    run.set_length(0);
    run.set_binding_id("tw1");
    indicator.styled_runs_mut().push(run);
    bind(&mut p, "truncationText", ident_expr("more"));
    bind(&mut p, "run:tw1:color", ident_expr("accent"));
    let art = render_with_state(p, r##"{"more":" Read more","accent":"#00ff00"}"##);
    let html = &art.shell_root_html;
    assert!(html.contains("<template ae-fit-i ae-runs=\""), "{html}");
    assert!(
        html.contains(
            "<span style=\"color: #00ff00\" data-ae-run=\"tw1\"> Read more</span></template>"
        ),
        "{html}"
    );
    assert!(html.contains(":fit-i:"), "{html}");
    assert!(html.contains(":run.tw1.color:"), "{html}");
}

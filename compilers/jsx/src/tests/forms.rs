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

//! Forms end to end: form and button attributes, the typed input nodes, `onSubmit` boilerplate,
//! `<select>` options.
//!
//! Split out of `lib.rs`'s tests (Stage 2.2); a child of `crate::tests`, so
//! `use super::*` sees the crate root and the shared SSR helpers.
#![cfg(test)]

use super::*;

#[test]
fn form_and_button_attributes_lower_to_typed_fields_and_render() {
    let tsx = r#"
            import { Box, Button } from 'aetherux';

            export default function FormDemo() {
                return (
                    <Box id="container">
                        <form action="/api/login" method="post" target="_blank" noValidate>
                            <input type="text" name="username" placeholder="Username" required />
                            <button type="submit" disabled={false} formAction="/api/custom-submit">Log In</button>
                            <Button variant="primary" size="lg" disabled>Disabled Button</Button>
                        </form>
                    </Box>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("TSX UPB compile failed for FormDemo");
    assert!(!pb_bytes.is_empty());

    let screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes)
        .expect("Failed to parse UIScreen from pure UPB wire bytes");

    let form_node = screen.root().children().get(0).unwrap();
    assert_eq!(form_node.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(form_node.a11y_role().to_str().unwrap(), "form");
    assert_eq!(form_node.semantic_tag(), layout_rust_proto::SemanticTag::Form);

    let btn1_node = form_node.children().get(1).unwrap();
    assert_eq!(btn1_node.r#type(), layout_rust_proto::NodeType::Button);
    assert_eq!(btn1_node.a11y_role().to_str().unwrap(), "button");

    let btn2_node = form_node.children().get(2).unwrap();
    assert_eq!(btn2_node.r#type(), layout_rust_proto::NodeType::Button);
    assert_eq!(btn2_node.variant(), layout_rust_proto::ComponentVariant::Primary);
    assert_eq!(btn2_node.size(), layout_rust_proto::ComponentSize::Lg);

    // Verify SSR single-pass produces semantic HTML
    let artifacts = ssr_artifacts(&pb_bytes, "/form-demo");

    let html = &artifacts.shell_root_html;
    assert!(html.contains("<form"), "Missing <form in HTML: {}", html);
    assert!(html.contains("action=\"/api/login\""), "Missing action in HTML: {}", html);
    assert!(html.contains("method=\"post\""), "Missing method in HTML: {}", html);
    assert!(html.contains("target=\"_blank\""), "Missing target in HTML: {}", html);
    assert!(html.contains("novalidate"), "Missing novalidate in HTML: {}", html);
    assert!(html.contains("</form>"), "Missing </form> in HTML: {}", html);
    assert!(
        !html.contains(&format!("<form class=\"{}\"", CLASS_BOX)),
        "Form should not have ae-box class: {}",
        html
    );

    assert!(html.contains("type=\"submit\""), "Button 1 missing type: {}", html);
    assert!(
        html.contains("formaction=\"/api/custom-submit\""),
        "Button 1 missing formaction: {}",
        html
    );
    assert!(
        html.contains(&format!("class=\"{} {}\"", CLASS_BUTTON_PRIMARY, CLASS_BUTTON_LG)),
        "Button 2 missing classes: {}",
        html
    );
    assert!(html.contains("disabled"), "Button 2 missing disabled: {}", html);
    assert!(html.contains("Disabled Button"), "Button 2 missing text: {}", html);
    assert!(
        !html.contains(&format!("\"{}\"", CLASS_BUTTON)),
        "HTML should not contain legacy plain ae-button class: {}",
        html
    );
}

#[test]
fn form_controls_lower_to_typed_input_nodes() {
    let tsx = r#"
            import Aether from 'aether';
            export default function FormTest() {
                return (
                    <Box id="root">
                        <fieldset>
                            <legend>User Credentials</legend>
                            <label htmlFor="user_input">Username</label>
                            <input id="user_input" type="text" placeholder="Enter username" defaultValue="john" required={true} autoFocus={true} />
                            <input id="cb_input" type="checkbox" defaultChecked={true} />
                            <input id="radio_input" type="radio" name="gender" value="male" />
                            <input id="range_input" type="range" min={0} max={100} step={5} />
                            <input id="date_input" type="date" />
                            <textarea id="bio" rows={4} cols={30} defaultValue="My bio" />
                        </fieldset>
                        <fieldset>
                            <legend>Preferences</legend>
                            <Checkbox id="cb_custom" defaultChecked={true} />
                            <RadioButton id="rb_custom" value="option1" />
                            <Slider id="slider_custom" min={10} max={50} />
                            <Switch id="switch_custom" defaultChecked={true} />
                            <select id="role_select">
                                <optgroup label="Engineering">
                                    <option value="frontend">Frontend</option>
                                    <option value="backend">Backend</option>
                                </optgroup>
                            </select>
                            <datalist id="suggestions">
                                <option value="Suggestion 1" />
                            </datalist>
                            <output htmlFor="range_input">50</output>
                        </fieldset>
                    </Box>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Phase 7 form controls compilation failed");

    let screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes)
        .expect("Failed to parse UIScreen from wire bytes");

    let root = screen.root();
    assert_eq!(root.children().len(), 2, "Root should have 2 fieldsets");

    let fs1 = root.children().get(0).unwrap();
    assert_eq!(fs1.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(fs1.semantic_tag(), layout_rust_proto::SemanticTag::Fieldset);

    // fs1 children: legend, label, input, input(checkbox), input(radio), input(range), input(date),
    // textarea
    let legend1 = fs1.children().get(0).unwrap();
    assert_eq!(legend1.r#type(), layout_rust_proto::NodeType::Text);
    assert_eq!(legend1.semantic_tag(), layout_rust_proto::SemanticTag::Legend);

    let label1 = fs1.children().get(1).unwrap();
    assert_eq!(label1.semantic_tag(), layout_rust_proto::SemanticTag::Label);

    let text_input = fs1.children().get(2).unwrap();
    assert_eq!(text_input.r#type(), layout_rust_proto::NodeType::Input);

    let cb_input = fs1.children().get(3).unwrap();
    assert_eq!(cb_input.r#type(), layout_rust_proto::NodeType::Checkbox);

    let radio_input = fs1.children().get(4).unwrap();
    assert_eq!(radio_input.r#type(), layout_rust_proto::NodeType::RadioButton);

    let range_input = fs1.children().get(5).unwrap();
    assert_eq!(range_input.r#type(), layout_rust_proto::NodeType::Slider);

    let date_input = fs1.children().get(6).unwrap();
    assert_eq!(date_input.r#type(), layout_rust_proto::NodeType::DatePicker);

    let textarea = fs1.children().get(7).unwrap();
    assert_eq!(textarea.r#type(), layout_rust_proto::NodeType::Input);
    assert!(textarea.input_multiline(), "textarea must have input_multiline = true");

    let fs2 = root.children().get(1).unwrap();
    // fs2 children: legend, Checkbox, RadioButton, Slider, Switch, select, datalist, output
    let cb_custom = fs2.children().get(1).unwrap();
    assert_eq!(cb_custom.r#type(), layout_rust_proto::NodeType::Checkbox);

    let rb_custom = fs2.children().get(2).unwrap();
    assert_eq!(rb_custom.r#type(), layout_rust_proto::NodeType::RadioButton);

    let slider_custom = fs2.children().get(3).unwrap();
    assert_eq!(slider_custom.r#type(), layout_rust_proto::NodeType::Slider);

    let switch_custom = fs2.children().get(4).unwrap();
    assert_eq!(switch_custom.r#type(), layout_rust_proto::NodeType::Switch);

    let select_custom = fs2.children().get(5).unwrap();
    assert_eq!(select_custom.r#type(), layout_rust_proto::NodeType::Picker);

    let datalist = fs2.children().get(6).unwrap();
    assert_eq!(datalist.semantic_tag(), layout_rust_proto::SemanticTag::Datalist);

    let output = fs2.children().get(7).unwrap();
    assert_eq!(output.r#type(), layout_rust_proto::NodeType::Text);
    assert_eq!(output.semantic_tag(), layout_rust_proto::SemanticTag::Output);

    // Verify SSR single-pass produces semantic HTML
    let artifacts = ssr_artifacts(&pb_bytes, "/form-test");

    let html = &artifacts.shell_root_html;
    assert!(html.contains("<fieldset"), "Missing <fieldset in HTML: {}", html);
    assert!(html.contains("<legend"), "Missing <legend in HTML: {}", html);
    assert!(html.contains("<label"), "Missing <label in HTML: {}", html);
    assert!(html.contains("for=\"user_input\""), "Missing for=\"user_input\" in HTML: {}", html);
    assert!(html.contains("<input type=\"text\""), "Missing <input type=text in HTML: {}", html);
    assert!(
        html.contains("<input type=\"checkbox\""),
        "Missing <input type=checkbox in HTML: {}",
        html
    );
    assert!(html.contains("<input type=\"radio\""), "Missing <input type=radio in HTML: {}", html);
    assert!(html.contains("<input type=\"range\""), "Missing <input type=range in HTML: {}", html);
    assert!(html.contains("<input type=\"date\""), "Missing <input type=date in HTML: {}", html);
    assert!(html.contains("<textarea"), "Missing <textarea in HTML: {}", html);
    assert!(html.contains("<select"), "Missing <select in HTML: {}", html);
    assert!(html.contains("<optgroup"), "Missing <optgroup in HTML: {}", html);
    assert!(html.contains("<option"), "Missing <option in HTML: {}", html);
    assert!(html.contains("<datalist"), "Missing <datalist in HTML: {}", html);
    assert!(html.contains("<output"), "Missing <output in HTML: {}", html);
}

#[test]
fn test_form_onsubmit_event_boilerplate_and_array_spread() {
    let tsx = r#"
        import React, { useState } from 'react';

        export default function FormApp() {
            const [recentApps, setRecentApps] = useState([]);
            const handleLaunch = () => {
                while (false) {}
                const updated = ["item1", ...recentApps].slice(0, 4);
                setRecentApps(updated);
            };

            return (
                <Box id="root">
                    <form id="my_form" onSubmit={(e) => {
                        e.preventDefault();
                        handleLaunch();
                    }}>
                        <Input id="url_input" />
                        <Button id="submit_btn" type="submit">Go</Button>
                    </form>
                </Box>
            );
        }
        "#;

    let pb_bytes = compile_str(tsx).expect("Failed to compile TSX");
    let screen =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("Failed to parse UIScreen");
    let root = screen.root();
    let form_node = root.children().get(0).unwrap();
    assert_eq!(form_node.id(), "my_form");
    assert_eq!(form_node.actions().len(), 1);
    let form_act = form_node.actions().get(0).unwrap();
    assert_eq!(form_act.trigger(), TRIGGER_SUBMIT);
    // Verify script payload does NOT contain e.preventDefault()
    assert!(!form_act.script_payload().contains("preventDefault"));
    assert!(form_act.script_payload().contains("handleLaunch"));

    // Verify SSR transcode produces ae-submit (and NOT ae-enter) on <form>
    let artifacts = ssr_artifacts_with(
        &pb_bytes,
        "/form-app",
        aether_web_ssr::CompilationMode::Development,
        true,
    );

    let html = &artifacts.shell_root_html;
    assert!(html.contains(&format!("{}=\"", ATTR_SUBMIT)), "Form should have ae-submit: {}", html);
    assert!(
        !html.contains(&format!("{}=\"", ATTR_ENTER)),
        "Form should NOT have ae-enter: {}",
        html
    );

    // Verify manifest omits unused `var e = ...` boilerplate when e is not referenced
    let manifest = &artifacts.route_scripts.page_js;
    assert!(
        !manifest.contains("var e ="),
        "Manifest should omit unused var e boilerplate: {}",
        manifest
    );

    // Verify array spread in extracted helper contains spread operator with reactive state.
    // An untrusted route's module is only in its sandbox script; a trusted
    // route's is at the end of its page script.
    let scripts = &artifacts.route_scripts;
    let script_mod = scripts.sandbox_js.clone().unwrap_or_else(|| scripts.page_js.clone());
    assert!(
        script_mod.contains("...Aether.read(`recentApps`)")
            || script_mod.contains("...Aether.read(\"recentApps\")"),
        "Script module missing array spread: {}",
        script_mod
    );
}

#[test]
fn test_select_option_lowering_to_select_options() {
    let tsx = r#"
            import Aether from 'aether';
            export default function App() {
                return (
                    <select id="country" name="country" value="ca">
                        <option value="us">United States</option>
                        <option value="ca">Canada</option>
                        <option value="mx" disabled>Mexico</option>
                        <option>Other</option>
                    </select>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Failed to compile TSX with select and options");
    let screen =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("Failed to parse UIScreen");
    let root = screen.root();
    assert_eq!(root.id(), "country");
    assert_eq!(root.r#type(), layout_rust_proto::NodeType::Picker);
    // Children must be 0 because option children are lowered to select_options
    assert_eq!(root.children().len(), 0, "Option children must not remain in children list");
    assert_eq!(root.select_options().len(), 4);
    assert_eq!(root.select_options().get(0).unwrap().label(), "United States");
    assert_eq!(root.select_options().get(0).unwrap().value(), "us");
    assert_eq!(root.select_options().get(0).unwrap().disabled(), false);

    assert_eq!(root.select_options().get(1).unwrap().label(), "Canada");
    assert_eq!(root.select_options().get(1).unwrap().value(), "ca");

    assert_eq!(root.select_options().get(2).unwrap().label(), "Mexico");
    assert_eq!(root.select_options().get(2).unwrap().value(), "mx");
    assert_eq!(root.select_options().get(2).unwrap().disabled(), true);

    // "Other" without explicit value defaults value to label
    assert_eq!(root.select_options().get(3).unwrap().label(), "Other");
    assert_eq!(root.select_options().get(3).unwrap().value(), "Other");

    let artifacts = ssr_artifacts(&pb_bytes, "/select-test");
    let html = &artifacts.shell_root_html;
    assert!(html.contains("<select"), "Missing <select in HTML: {}", html);
    assert!(
        html.contains("<option value=\"us\">United States</option>"),
        "Missing US option in HTML: {}",
        html
    );
    assert!(
        html.contains("<option value=\"ca\" selected>Canada</option>"),
        "Missing Canada option with selected in HTML: {}",
        html
    );
    assert!(
        html.contains("<option value=\"mx\" disabled>Mexico</option>"),
        "Missing Mexico option with disabled in HTML: {}",
        html
    );
    assert!(
        html.contains("<option value=\"Other\">Other</option>"),
        "Missing Other option in HTML: {}",
        html
    );
}

/// A code editor seeded with a JSON document: the string seed is a string
/// from the compiler to the first paint. It ships as `string_value`, the
/// page's `dynamic_state` (what the runtime hydrates from) carries it as a
/// JSON string, and the server-rendered `<textarea>` shows the document
/// itself, with no trailing-newline workaround in the source.
#[test]
fn json_text_seed_reaches_the_first_paint_as_a_string() {
    let tsx = r#"
            export default function Editor() {
                const [code, setCode] = useState('{\n  "kind": "plan2d",\n  "walls": [1, 2]\n}');
                return (
                    <Box id="root">
                        <textarea id="editor" value={code} onChange={(e) => setCode(e.target.value)} />
                        <Text id="echo">{code}</Text>
                    </Box>
                );
            }
        "#;
    let document = "{\n  \"kind\": \"plan2d\",\n  \"walls\": [1, 2]\n}";
    let pb_bytes = compile_str(tsx).expect("compile");
    let screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("parse");
    let seed = screen.initial_state().get("code").expect("seed `code`");
    assert!(seed.has_string_value(), "{seed:?}");
    assert_eq!(seed.string_value(), document);

    let artifacts = ssr_artifacts(&pb_bytes, "/editor");
    assert_eq!(artifacts.dynamic_state["code"], serde_json::Value::String(document.to_string()));
    let html = artifacts.render_shell_root_with_state(&artifacts.dynamic_state);
    let escaped = document.replace('"', "&quot;");
    let shown = html.matches(document).count() + html.matches(escaped.as_str()).count();
    assert!(shown >= 2, "the textarea and the echo must both show the document itself: {html}");
    assert!(!html.contains("[object Object]"), "{html}");
}

/// Compiles `body` as the root of a screen with a numeric state `x`.
fn compile_numeric_attrs(body: &str) -> Vec<u8> {
    let tsx = format!(
        r#"
            import {{ Box, Slider, useState }} from 'aetherux';
            const MIN = -0.35;
            const ALIAS = MIN;
            const STEP = 2;
            function Shift({{ low, x }}) {{
                return <Slider min={{low}} max={{0.35}} step={{0.01}} value={{x}} />;
            }}
            export default function Demo() {{
                const [x, setX] = useState(0);
                const local = -0.35;
                return <Box>{body}</Box>;
            }}
        "#
    );
    compile_str(&tsx).unwrap_or_else(|e| panic!("{body}: {e:?}"))
}

#[test]
fn negative_numeric_attributes_lower_like_positive_ones() {
    for min in [
        "{-0.35}",
        "{(-0.35)}",
        "{-(0.35)}",
        "{-0.35 as number}",
        "{local}",
        "{MIN}",
        "{ALIAS}",
        "\"-0.35\"",
    ] {
        let pb = compile_numeric_attrs(&format!(
            "<Slider min={min} max={{0.35}} step={{0.01}} value={{x}} />"
        ));
        assert_negative_slider(&pb, min);
    }
    // Through a component's prop.
    assert_negative_slider(&compile_numeric_attrs("<Shift low={-0.35} x={x} />"), "prop");
}

fn assert_negative_slider(pb: &[u8], case: &str) {
    let screen = aether_web_ssr::parse_upb_screen_from_bytes(pb).unwrap();
    let slider = screen.root().children().get(0).unwrap();
    assert_eq!(slider.r#type(), layout_rust_proto::NodeType::Slider, "{case}");
    assert_eq!(slider.min_value().number(), -0.35, "{case}");
    assert_eq!(slider.max_value().number(), 0.35, "{case}");
    let rules: Vec<_> =
        slider.validation_rules().iter().map(|r| r.rule_type().to_string()).collect();
    assert_eq!(rules, ["min", "max"], "{case}");
    let html = ssr_artifacts(pb, "/slider").shell_root_html;
    for attr in ["min=\"-0.35\"", "max=\"0.35\"", "step=\"0.01\"", " value=\"0\""] {
        assert!(html.contains(attr), "{case}: missing {attr} in {html}");
    }
}

#[test]
fn signed_literals_reach_typed_numeric_fields() {
    let pb = compile_numeric_attrs(
        "<Box tabIndex={-1} aria-valuemin={-10} aria-valuenow={-2.5} aria-valuemax={+10} />",
    );
    let screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb).unwrap();
    let node = screen.root().children().get(0).unwrap();
    assert_eq!(node.tab_index(), -1);
    assert_eq!(node.a11y_value_min(), -10.0);
    assert_eq!(node.a11y_value_now(), -2.5);
    assert_eq!(node.a11y_value_max(), 10.0);
    assert!(node.state_bindings().is_empty());
}

#[test]
fn negative_zero_is_zero_and_a_negated_state_stays_a_binding() {
    let pb = compile_numeric_attrs("<Slider min={-0} max={5} value={x} />");
    let screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb).unwrap();
    let min = screen.root().children().get(0).unwrap().min_value().number();
    assert!(min == 0.0 && min.is_sign_positive(), "{min}");
    assert!(ssr_artifacts(&pb, "/slider").shell_root_html.contains("min=\"0\""));

    // Not literals: bound, never folded into a wrong constant.
    let pb = compile_numeric_attrs("<Slider min={-x} max={5} value={x} disabled={!x} />");
    let screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb).unwrap();
    let slider = screen.root().children().get(0).unwrap();
    assert!(!slider.has_min_value());
    let bound: Vec<_> = slider
        .state_bindings()
        .iter()
        .map(|b| aether_style_kv::effective_binding_key(b).to_string())
        .collect();
    assert!(bound.iter().any(|k| k == "min"), "{bound:?}");
    assert!(bound.iter().any(|k| k == "disabled"), "{bound:?}");
}

#[test]
fn negative_literals_render_wherever_they_are_written() {
    for (body, expected) in [
        // Typed or passthrough attributes, written statically.
        ("<Box tabIndex={-1} />", "tabindex=\"-1\""),
        ("<Box aria-valuemin={-10} />", "aria-valuemin=\"-10\""),
        ("<Box data-offset={-5} />", "data-offset=\"-5\""),
        ("<li value={-3} />", "value=\"-3\""),
        (
            "<meter min={-5} max={5} low={-2} high={2} value={-1} />",
            "value=\"-1\" min=\"-5\" max=\"5\" low=\"-2\" high=\"2\"",
        ),
        ("<Slider min={5 as number} max={9} />", "min=\"5\""),
        ("<input type=\"number\" step={STEP} />", "step=\"2\""),
        ("<Slider max={1} value={0.5} />", " value=\"0.5\""),
        ("<Slider max={1} defaultValue={0.5} />", " value=\"0.5\""),
        // SVG attributes with no field of their own.
        ("<svg><text x={1} dx={-4}>a</text></svg>", "dx=\"-4\""),
        // Bound, or typed from a signed literal.
        ("<Box marginTop={-8} />", "margin-top: -8px"),
        ("<Box zIndex={-1} />", "z-index: -1"),
        ("<Text text={-5} />", "-5<!--"),
        ("<Slider min={-1} max={1} value={-0.5} />", "min=\"-1\" max=\"1\" value=\"-0.5\""),
        ("<Slider min={-1} max={1} defaultValue={-0.5} />", " value=\"-0.5\""),
    ] {
        let html = ssr_artifacts(&compile_numeric_attrs(body), "/numbers").shell_root_html;
        assert!(html.contains(expected), "{body}: missing {expected} in {html}");
    }
}

#[test]
fn a_cycle_of_module_constants_is_reported_not_followed() {
    let tsx = r#"
        const A = B;
        const B = A;
        export default function Demo() {
            return <Slider min={A} max={5} />;
        }
    "#;
    assert!(format!("{:?}", compile_str(tsx).unwrap_err()).contains("AE1056"));
}

/// `marginTop={8}` as an attribute is `style={{ marginTop: 8 }}`: the bound
/// form always was, and the static one used to reach no renderer.
#[test]
fn a_static_style_attribute_is_the_style_entry() {
    for (attribute, entry) in [
        ("marginTop={8}", "marginTop: 8"),
        ("marginTop=\"8px\"", "marginTop: '8px'"),
        ("zIndex={3}", "zIndex: 3"),
        ("flex={1}", "flex: 1"),
        ("opacity={0.5}", "opacity: 0.5"),
        ("fontWeight=\"700\"", "fontWeight: '700'"),
        ("backgroundColor=\"#00ff00\"", "backgroundColor: '#00ff00'"),
        ("paddingHorizontal={12}", "paddingHorizontal: 12"),
        ("padding=\"4px 8px\"", "padding: '4px 8px'"),
    ] {
        let styled = |props: &str| {
            let pb = compile_numeric_attrs(&format!("<Box id=\"b\" {props} />"));
            let screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb).unwrap();
            let node = screen.root().children().get(0).unwrap();
            assert!(node.has_layout_style(), "{props}");
            assert!(node.component_props().is_empty(), "{props}");
            pb
        };
        assert_eq!(styled(attribute), styled(&format!("style={{{{ {entry} }}}}")), "{attribute}");
    }
}

#[test]
fn names_that_are_not_styles_on_their_element_keep_their_meaning() {
    let pb = compile_numeric_attrs("<table border=\"1\"><tbody /></table>");
    assert!(ssr_artifacts(&pb, "/t").shell_root_html.contains(" border=\"1\""));

    // An SVG root's opacity is its own field; a style would apply it again.
    let pb = compile_numeric_attrs("<svg opacity={0.5} />");
    let screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb).unwrap();
    let svg = screen.root().children().get(0).unwrap();
    assert!(svg.svg_element().has_opacity());
    assert!(!svg.layout_style().has_opacity());

    // A constant `flex` stays the binding the web reads.
    let pb = compile_numeric_attrs("<Box flex={STEP} />");
    assert!(ssr_artifacts(&pb, "/f").shell_root_html.contains("flex: 2"));
}

#[test]
fn a_name_that_shadows_a_module_constant_wins() {
    let tsx = r#"
        const LOW = -5;
        export default function Demo() {
            const [LOWS] = useState([1, 2]);
            return <Box>{LOWS.map((LOW) => <Slider key={LOW} min={LOW} max={9} />)}</Box>;
        }
    "#;
    let pb = compile_str(tsx).unwrap();
    let html = ssr_artifacts(&pb, "/shadow").shell_root_html;
    assert!(!html.contains("min=\"-5\""), "{html}");
}

#[test]
fn negative_options_are_choices() {
    let pb = compile_numeric_attrs("<Picker options={[-1, 0, 1]} />");
    let screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb).unwrap();
    let picker = screen.root().children().get(0).unwrap();
    let labels: Vec<_> = picker.select_options().iter().map(|o| o.label().to_string()).collect();
    assert_eq!(labels, ["-1", "0", "1"]);
}

#[test]
fn slider_emits_distinct_on_input_and_on_change_triggers_and_attrs() {
    let tsx = r#"
        export default function Demo() {
            const [val, setVal] = useState(10);
            const [committed, setCommitted] = useState(10);
            const [other, setOther] = useState(0);
            return (
                <Box>
                    <Slider
                        id="both"
                        min={0}
                        max={100}
                        value={val}
                        onInput={(e) => setVal(e.target.value)}
                        onChange={(e) => setCommitted(e.target.value)}
                    />
                    <Slider
                        id="commit_only"
                        min={0}
                        max={100}
                        value={val}
                        onChange={(e) => setOther(e.target.value)}
                    />
                </Box>
            );
        }
    "#;
    let pb = compile_str(tsx).unwrap();
    let screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb).unwrap();
    let both = screen.root().children().get(0).unwrap();
    let commit_only = screen.root().children().get(1).unwrap();
    assert_eq!(both.input_state_key().to_string(), "val");
    let both_triggers: Vec<_> = both.actions().iter().map(|a| a.trigger().to_string()).collect();
    assert!(both_triggers.contains(&"onChange".to_string()), "{both_triggers:?}");

    // Declined two-way binding on Slider preserves `onChange` (commit) instead of rewriting to `onInput`.
    let commit_triggers: Vec<_> =
        commit_only.actions().iter().map(|a| a.trigger().to_string()).collect();
    assert_eq!(commit_triggers, vec!["onChange"]);

    let html = ssr_artifacts(&pb, "/slider").shell_root_html;
    assert!(html.contains("ae-change="), "{html}");
}

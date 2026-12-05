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

//! Attributes end to end: `title`/a11y hints, global attributes and `hidden`, animation classes,
//! experiment and visual-element attributes, telemetry spellings, drag and drop, the web-only and
//! deprecated findings under `strict`.
//!
//! Split out of `lib.rs`'s tests (Stage 2.2); a child of `crate::tests`, so
//! `use super::*` sees the crate root and the shared SSR helpers.
#![cfg(test)]

use super::*;

#[test]
fn test_jsx_attribute_lowering_and_title_a11y_hint() {
    use aether_web_ssr::CompilerProfile;

    let tsx = r#"
            export default function App() {
                return (
                    <Box id="card" title="Card Tooltip" aria-label="Card Label" aria-hidden="true" role="region" href="https://example.com">
                        <Text id="txt" title="Text Tooltip">Content</Text>
                    </Box>
                );
            }
        "#;
    let pb_bytes = lower::compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Permissive)
        .expect("Compilation failed");
    let screen =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("Failed to parse UIScreen");

    assert_eq!(screen.title(), ""); // screen.title is not clobbered by node title attribute!
    let root = screen.root();
    assert_eq!(root.id(), "card");
    assert_eq!(root.a11y_hint(), "Card Tooltip");
    assert_eq!(root.a11y_label(), "Card Label");
    assert!(root.a11y_hidden());
    assert_eq!(root.a11y_role(), "region");
    assert_eq!(root.url(), "https://example.com");
    // Typed only: these must not be duplicated into either untyped map.
    assert!(
        root.html_passthrough().get("aria-hidden").is_none()
            && root.component_props().get("aria-hidden").is_none()
    );
    assert!(
        root.html_passthrough().get("role").is_none()
            && root.component_props().get("role").is_none()
    );

    let txt = root.children().get(0).unwrap();
    assert_eq!(txt.id(), "txt");
    assert_eq!(txt.node_title(), "Text Tooltip");
    assert_eq!(txt.a11y_hint(), "Text Tooltip");
}

#[test]
fn test_global_attributes_and_non_destructive_hidden() {
    let tsx = r#"
            export default function TestGlobalAttrs() {
                return (
                    <Box
                        id="test-box"
                        hidden
                        tabIndex={0}
                        inert
                        autoFocus
                        aria-current="page"
                        aria-labelledby="label-id"
                        lang="fr"
                        data-testid="box-test"
                        data-custom="val"
                    >
                        <p align="center">Centered Paragraph</p>
                        <pre wrap>Preformatted Text</pre>
                        <hr size="2" noshade />
                    </Box>
                );
            }
        "#;

    let pb_bytes = lower::compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Permissive)
        .expect("Compilation failed");

    let screen =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("Failed to parse UIScreen");
    let root = screen.root();
    assert_eq!(root.id(), "test-box");

    let has_aria_current_prop = root.a11y_current().to_str().unwrap_or("") == "page";
    let has_aria_labelledby_prop = root.a11y_labelled_by().to_str().unwrap_or("") == "label-id";
    assert!(
        !root.html_passthrough().contains_key("data-custom"),
        "data-custom must not leak into html_passthrough"
    );
    let has_data_custom =
        root.data_attributes().get("custom").map(|v| v.to_str().unwrap() == "val").unwrap_or(false);

    // Tier 12: `hidden` and `inert` are typed UINode fields now. They used
    // to be scanned out of html_passthrough here, which is exactly the map
    // Android and iOS never read.
    assert!(root.has_hidden(), "hidden must be set");
    assert!(root.hidden(), "hidden property missing");
    assert!(root.has_inert(), "inert must be set");
    assert!(root.inert(), "inert property missing");
    // Both were written as bare valueless JSX attributes above, which is
    // the HTML boolean spelling and must still resolve to true.
    for key in [ATTR_STD_HIDDEN, PROP_INERT] {
        assert!(!root.html_passthrough().contains_key(key), "{} leaked into html_passthrough", key);
        assert!(!root.component_props().contains_key(key), "{} leaked into component_props", key);
    }
    assert!(root.auto_focus(), "autofocus must land on its typed field");
    assert!(has_aria_current_prop, "aria-current property missing");
    assert!(has_aria_labelledby_prop, "aria-labelledby property missing");
    assert_eq!(root.language_tag().to_str().unwrap(), "fr", "lang must land on its typed field");
    assert_eq!(
        root.test_id().to_str().unwrap(),
        "box-test",
        "first-class test_id missing or mismatch"
    );
    assert!(has_data_custom, "data-custom property missing");

    // Verify opacity is NOT mutated (was kept default, preserving CSS cascade)
    assert_eq!(root.layout_style().opacity(), 0.0); // default proto float is 0 if unset or 1 if set

    // Verify SSR HTML Emission
    let artifacts = ssr_artifacts(&pb_bytes, "/global");

    let html = &artifacts.shell_root_html;
    assert!(html.contains(" hidden"), "HTML missing hidden attribute: {}", html);
    assert!(
        !html.contains("display: none"),
        "HTML should NOT contain inline display: none from hidden: {}",
        html
    );
    assert!(html.contains(" inert"), "HTML missing inert attribute: {}", html);
    assert!(html.contains(" autofocus"), "HTML missing autofocus attribute: {}", html);
    assert!(html.contains(" tabindex=\"0\""), "HTML missing tabindex attribute: {}", html);
    assert!(
        html.contains(" aria-current=\"page\""),
        "HTML missing aria-current attribute: {}",
        html
    );
    assert!(
        html.contains(" aria-labelledby=\"label-id\""),
        "HTML missing aria-labelledby attribute: {}",
        html
    );
    assert!(html.contains(" lang=\"fr\""), "HTML missing lang attribute: {}", html);
    assert!(
        html.contains(" data-testid=\"box-test\""),
        "HTML missing data-testid attribute: {}",
        html
    );
    assert!(html.contains(" data-custom=\"val\""), "HTML missing data-custom attribute: {}", html);
    assert!(
        html.contains("<p") && html.contains("Centered Paragraph</p>"),
        "HTML missing paragraph: {}",
        html
    );
    assert!(
        html.contains("<pre") && html.contains("Preformatted Text</pre>"),
        "HTML missing pre: {}",
        html
    );
    assert!(html.contains("<hr"), "HTML missing hr: {}", html);
}

#[test]
fn test_web_only_and_deprecated_diagnostics_strict_mode() {
    let tsx_popover = r#"
            export default function TestPopover() {
                return <Box popover="auto">Popover</Box>;
            }
        "#;
    let res_popover =
        lower::compile_tsx_to_protobuf_with_profile(tsx_popover, CompilerProfile::Strict);
    assert!(res_popover.is_err());
    let err = res_popover.unwrap_err();
    assert!(err.contains("warning[AE1020]") && err.contains("'popover'"), "{err}");

    let tsx_translate = r#"
            export default function TestTranslate() {
                return <Text translate="no">No Translate</Text>;
            }
        "#;
    let res_translate =
        lower::compile_tsx_to_protobuf_with_profile(tsx_translate, CompilerProfile::Strict);
    assert!(res_translate.is_err());
    let err = res_translate.unwrap_err();
    assert!(err.contains("warning[AE1020]") && err.contains("'translate'"), "{err}");

    let tsx_content_editable = r#"
            export default function TestContentEditable() {
                return <Text contentEditable="true">Editable</Text>;
            }
        "#;
    let res_ce =
        lower::compile_tsx_to_protobuf_with_profile(tsx_content_editable, CompilerProfile::Strict);
    assert!(res_ce.is_err());
    let err = res_ce.unwrap_err();
    assert!(err.contains("warning[AE1020]") && err.contains("'contentEditable'"), "{err}");

    let tsx_clipboard = r#"
            export default function TestClipboard() {
                return <Box onCopy="handleCopy">Clipboard</Box>;
            }
        "#;
    let res_clip =
        lower::compile_tsx_to_protobuf_with_profile(tsx_clipboard, CompilerProfile::Strict);
    assert!(res_clip.is_err());
    let err = res_clip.unwrap_err();
    assert!(err.contains("warning[AE1035]") && err.contains("'onCopy'"), "{err}");

    let tsx_align = r#"
            export default function TestAlign() {
                return <Text align="center">Aligned</Text>;
            }
        "#;
    let res_align = lower::compile_tsx_to_protobuf_with_profile(tsx_align, CompilerProfile::Strict);
    assert!(res_align.is_err());
    let err = res_align.unwrap_err();
    assert!(err.contains("warning[AE1036]") && err.contains("'align'"), "{err}");

    let tsx_wrap = r#"
            export default function TestWrap() {
                return <Text wrap>Wrap</Text>;
            }
        "#;
    let res_wrap = lower::compile_tsx_to_protobuf_with_profile(tsx_wrap, CompilerProfile::Strict);
    assert!(res_wrap.is_err());
    let err = res_wrap.unwrap_err();
    assert!(err.contains("warning[AE1036]") && err.contains("'wrap'"), "{err}");

    let tsx_hr = r#"
            export default function TestHr() {
                return <Box noshade />;
            }
        "#;
    let res_hr = lower::compile_tsx_to_protobuf_with_profile(tsx_hr, CompilerProfile::Strict);
    assert!(res_hr.is_err());
    let err = res_hr.unwrap_err();
    assert!(err.contains("warning[AE1036]") && err.contains("'noshade'"), "{err}");
}

#[test]
fn test_animation_lowering() {
    let tsx = r#"
            import { Box } from 'aetherux';

            export default function AnimDemo() {
                return (
                    <Box>
                        <Box className="skeleton-card animate-pulse" />
                        <Box className="spinner animate-spin" />
                        <Box animation="pulse 2s ease-in-out infinite" />
                        <Box infiniteAnimation="shimmer:#f0f0f0:#e0e0e0:1200" />
                    </Box>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Failed to compile TSX with animations");
    let screen =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("Failed to parse UIScreen");

    let root = screen.root();
    assert_eq!(root.children().len(), 4);

    let pulse_node = root.children().get(0).unwrap();
    assert!(pulse_node.has_animation());
    assert_eq!(pulse_node.animation().name().to_str().unwrap(), "ae-pulse");
    assert_eq!(
        pulse_node.animation().repeat_mode(),
        layout_rust_proto::AnimationRepeatMode::Infinite
    );
    assert_eq!(pulse_node.animation().tracks().len(), 1);

    let spin_node = root.children().get(1).unwrap();
    assert!(spin_node.has_animation());
    assert_eq!(spin_node.animation().name().to_str().unwrap(), "ae-spin");
    assert_eq!(spin_node.animation().tracks().len(), 1);

    let explicit_anim_node = root.children().get(2).unwrap();
    assert!(explicit_anim_node.has_animation());
    assert_eq!(explicit_anim_node.animation().name().to_str().unwrap(), "pulse");
    assert_eq!(explicit_anim_node.animation().duration_ms(), 2000);

    let shimmer_node = root.children().get(3).unwrap();
    assert!(shimmer_node.has_animation());
    assert_eq!(shimmer_node.animation().name().to_str().unwrap(), "shimmer");
    assert_eq!(shimmer_node.animation().duration_ms(), 1200);
    assert_eq!(shimmer_node.animation().tracks().len(), 1);
    assert_eq!(
        shimmer_node.animation().tracks().get(0).unwrap().property(),
        layout_rust_proto::AnimatedPropertyType::AnimatedPropertyBackgroundColor
    );
}

#[test]
fn test_drag_and_drop_lowering_and_strict_mode() {
    let tsx = r#"
            export default function DragDropTest() {
                const handleDragStart = () => { console.log('drag start'); };
                const handleDrop = () => { console.log('dropped'); };
                return (
                    <Box
                        draggable={true}
                        onDragStart={handleDragStart}
                        onDragEnd={() => console.log('drag end')}
                        onDragEnter={() => console.log('drag enter')}
                        onDragLeave={() => console.log('drag leave')}
                        onDragOver={(e) => console.log('drag over')}
                        onDrop={handleDrop}
                    >
                        Draggable Card
                    </Box>
                );
            }
        "#;

    // In Strict Mode (CompilerProfile::Strict), draggable is a first-class citizen and must compile
    // with 0 errors!
    let pb_bytes = lower::compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Strict)
        .expect("Drag and drop compilation should succeed in strict mode");

    let screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes)
        .expect("Failed to parse UIScreen from pure UPB wire bytes");

    let root = screen.root();
    assert!(root.draggable(), "draggable must be true");

    let triggers: Vec<String> =
        root.actions().iter().map(|a| a.trigger().to_str().unwrap().to_string()).collect();
    assert!(triggers.contains(&"onDragStart".to_string()), "Must contain onDragStart action");
    assert!(triggers.contains(&"onDragEnd".to_string()), "Must contain onDragEnd action");
    assert!(triggers.contains(&"onDragEnter".to_string()), "Must contain onDragEnter action");
    assert!(triggers.contains(&"onDragLeave".to_string()), "Must contain onDragLeave action");
    assert!(triggers.contains(&"onDragOver".to_string()), "Must contain onDragOver action");
    assert!(triggers.contains(&"onDrop".to_string()), "Must contain onDrop action");
}

#[test]
fn test_use_experiment_and_strict_ve_attributes() {
    let tsx = r#"
            import Aether, { useExperiment } from 'aether';

            export default function ExperimentScreen() {
                const isNewNav = useExperiment('new_nav_enabled', false);
                const [customTheme] = useExperiment('theme_variant', 'dark');

                return (
                    <Box
                        id="root"
                        data-ved="12345"
                        data-ve-id="45678"
                        data-ve-type="1"
                    >
                        {isNewNav && <Text id="t1">New Navigation</Text>}
                    </Box>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("Failed to parse UIScreen");

    // Verify initial_state contains sys.experiments
    let exp1 = screen
        .initial_state()
        .get("sys.experiments.new_nav_enabled")
        .expect("Missing sys.experiments.new_nav_enabled");
    assert_eq!(exp1.bool_value(), false);

    let exp2 = screen
        .initial_state()
        .get("sys.experiments.theme_variant")
        .expect("Missing sys.experiments.theme_variant");
    assert_eq!(exp2.string_value().to_str().unwrap(), "dark");

    // Verify root node tracking metadata is normalized to first-class proto fields
    let root = screen.root();
    assert_eq!(root.tracking_description().to_str().unwrap(), "12345");
    assert_eq!(root.tracking_id().to_str().unwrap(), "45678");
    assert_eq!(root.tracking_type().to_str().unwrap(), "1");

    // Verify SSR HTML renders canonical data-track-* attributes and suppresses duplicate aliases
    let artifacts = ssr_artifacts(&pb_bytes, "/test");

    let html = &artifacts.shell_root_html;
    assert!(html.contains("data-track-desc=\"12345\""));
    assert!(html.contains("data-track-id=\"45678\""));
    assert!(html.contains("data-track-type=\"1\""));
    assert!(!html.contains("data-ved="));
    assert!(!html.contains("data-ve-id="));
    assert!(!html.contains("data-ve-type="));
}

#[test]
fn test_telemetry_normalization_variants() {
    let tsx = r#"
            import Aether from 'aether';

            export default function TelemetryScreen() {
                return (
                    <Box id="root">
                        <Box id="b1" data-track-id="id1" data-track-type="btn" data-track-desc="desc1" />
                        <Box id="b2" trackingId="id2" trackingType="cta" trackingDescription="desc2" />
                        <Box id="b3" data-ve-id="id3" data-ve-type="card" data-ved="desc3" />
                    </Box>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("Failed to parse UIScreen");
    let root = screen.root();
    assert_eq!(root.children().len(), 3);

    let c1 = root.children().get(0).unwrap();
    assert_eq!(c1.tracking_id().to_str().unwrap(), "id1");
    assert_eq!(c1.tracking_type().to_str().unwrap(), "btn");
    assert_eq!(c1.tracking_description().to_str().unwrap(), "desc1");

    let c2 = root.children().get(1).unwrap();
    assert_eq!(c2.tracking_id().to_str().unwrap(), "id2");
    assert_eq!(c2.tracking_type().to_str().unwrap(), "cta");
    assert_eq!(c2.tracking_description().to_str().unwrap(), "desc2");

    let c3 = root.children().get(2).unwrap();
    assert_eq!(c3.tracking_id().to_str().unwrap(), "id3");
    assert_eq!(c3.tracking_type().to_str().unwrap(), "card");
    assert_eq!(c3.tracking_description().to_str().unwrap(), "desc3");

    let artifacts = ssr_artifacts(&pb_bytes, "/test");

    let html = &artifacts.shell_root_html;
    assert!(html.contains("data-track-id=\"id1\""));
    assert!(html.contains("data-track-type=\"btn\""));
    assert!(html.contains("data-track-desc=\"desc1\""));

    assert!(html.contains("data-track-id=\"id2\""));
    assert!(html.contains("data-track-type=\"cta\""));
    assert!(html.contains("data-track-desc=\"desc2\""));

    assert!(html.contains("data-track-id=\"id3\""));
    assert!(html.contains("data-track-type=\"card\""));
    assert!(html.contains("data-track-desc=\"desc3\""));
}

/// An editor whose `value` falls back to a template while its draft is empty
/// (`onChange` writes the draft): the server-rendered `<textarea>` and
/// `<input>` show the template, carry no two-way `ae-bind` to the draft
/// (which rendered them blank), and re-render from the expression through
/// `ae-vd` comments on every key it reads. A control whose `value` is the
/// state its handler writes keeps its `ae-bind`.
#[test]
fn computed_control_value_renders_on_first_paint_without_a_two_way_bind() {
    let tsx = r#"
            const TEMPLATE = "kind: plan2d";
            export default function Editor() {
                const [customText, setCustomText] = useState("");
                const [q, setQ] = useState("hello");
                const editorValue = useMemo(() => (customText === "" ? TEMPLATE : customText), [customText]);
                return (
                    <Box id="root">
                        <textarea id="editor" value={editorValue} onChange={(e) => setCustomText(e.target.value)} />
                        <input id="line" value={editorValue} onChange={(e) => setCustomText(e.target.value)} />
                        <input id="query" value={q} onChange={(e) => setQ(e.target.value)} />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("compile");
    let artifacts = ssr_artifacts(&pb_bytes, "/editor");
    let html = artifacts.render_shell_root_with_state(&artifacts.dynamic_state);
    // The control's opening tag, and a textarea's body after it.
    let tag = |id: &str| -> String {
        let at = html.find(&format!("id=\"{id}\"")).unwrap_or_else(|| panic!("no #{id}: {html}"));
        let start = html[..at].rfind('<').unwrap_or(0);
        let close = if html[start..].starts_with("<textarea") { "</textarea>" } else { ">" };
        let end = at + html[at..].find(close).unwrap_or(0) + 1;
        html[start..end].to_string()
    };
    let editor = tag("editor");
    assert!(editor.ends_with(">kind: plan2d<"), "the textarea shows the template: {editor}");
    let line = tag("line");
    assert!(line.contains("value=\"kind: plan2d\""), "the input shows the template: {line}");
    for control in [&editor, &line] {
        assert!(!control.contains("ae-bind"), "no two-way bind to the draft: {control}");
        assert!(control.contains("ae-input="), "the handler runs on every edit: {control}");
    }
    assert!(html.contains("<!--ae-vd:editor:"), "the textarea re-renders from its value: {html}");
    assert!(html.contains("<!--ae-vd:line:"), "the input re-renders from its value: {html}");
    assert!(html.contains(":customText-->"), "keyed on the draft: {html}");
    let query = tag("query");
    assert!(query.contains("ae-bind=\"q\""), "{query}");
    assert!(query.contains("value=\"hello\""), "{query}");
}

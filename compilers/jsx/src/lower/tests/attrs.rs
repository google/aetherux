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

//! Attribute lowering: the typed name/value table, the HTML passthrough and the untyped maps,
//! boolean presence, validation rules, gestures, two-way binding, `AE1066`.
//!
//! Split out of `lower/tests.rs` (Stage 2.2); a child of that module, so
//! `use super::*` sees the compiler's private items and the shared helpers.
#![cfg(test)]

use super::*;
use aether_style_kv::CssKeyword;

#[test]
fn test_array_options_and_gestures() {
    let tsx = r#"
            import { useState } from 'aether';
            export default function Gallery() {
                const [dragX, setDragX] = useState(0);
                return (
                    <Box>
                        <SegmentedControl
                            value="Weekly"
                            options={['Daily', 'Weekly', 'Monthly']}
                        />
                        <Box
                            onDoubleTap={() => setDragX(0)}
                            onLongPress={() => track("hold")}
                            onDrag={(dx: number) => setDragX(dx)}
                        />
                    </Box>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    let seg = root.children().get(0).unwrap();
    let opts: Vec<&str> =
        seg.select_options().iter().map(|o| o.label().to_str().unwrap()).collect();
    assert_eq!(opts, vec!["Daily", "Weekly", "Monthly"]);
    assert!(seg.component_props().get("options").is_none());
    let val_lv = seg.component_props().get("value").expect("Missing value prop");
    assert_eq!(val_lv.string_value().to_str().unwrap(), "Weekly");

    let gesture_box = root.children().get(1).unwrap();
    let triggers: Vec<String> =
        gesture_box.actions().iter().map(|a| a.trigger().to_str().unwrap().to_string()).collect();
    assert!(triggers.contains(&"onDoubleTap".to_string()));
    assert!(triggers.contains(&"onLongPress".to_string()));
    // A setter-only `onDrag` is fully expressed by the gesture keys; no
    // client dispatches an `onDrag` Action, so none is emitted.
    assert!(!triggers.contains(&"onDrag".to_string()));
    assert!(gesture_box.has_gesture());
    assert_eq!(gesture_box.gesture().drag_x_key().to_str().unwrap(), "dragX");
}

/// `sandbox` is HTML's token set: matched ASCII case-insensitively,
/// written lower-case and de-duplicated so the SSR's untrusted-route
/// strip sees one spelling; `none`/`false` pass through whole. A token
/// HTML does not define is AE1064 -- an error, because a misspelt
/// allow-same-origin moves a trust boundary -- and is left out; with
/// nothing recognised (the valueless form included) the attribute is
/// dropped and the platform default applies.
#[test]
fn sandbox_tokens_are_checked_against_the_html_list() {
    let compile = |attrs: &str| {
        let tsx = format!(
            "export default function App() {{\n    return <iframe id=\"f\" src=\"https://example.com/embed\" {} />;\n}}\n",
            attrs
        );
        let mut sink = DiagnosticSink::new();
        let bytes = compile_tsx_with_sink_and_profile(
            &tsx,
            Path::new("frame.tsx"),
            &mut sink,
            CompilerProfile::Permissive,
        )
        .expect("permissive compiles through errors");
        let screen = UIScreen::parse(&bytes).expect("parse UIScreen");
        let sandbox = screen.root().sandbox().to_str().unwrap().to_string();
        let ae1064: Vec<String> = sink
            .diagnostics()
            .iter()
            .filter(|d| d.code == "AE1064")
            .map(|d| d.message.clone())
            .collect();
        (sandbox, ae1064, sink)
    };

    let (sandbox, ae1064, _) = compile(r#"sandbox="Allow-Scripts allow-scripts ALLOW-FORMS""#);
    assert_eq!(sandbox, "allow-scripts allow-forms");
    assert!(ae1064.is_empty(), "{ae1064:?}");

    let (sandbox, ae1064, _) = compile(r#"sandbox="NONE""#);
    assert_eq!(sandbox, "none");
    assert!(ae1064.is_empty(), "{ae1064:?}");

    let (sandbox, ae1064, sink) = compile(r#"sandbox="allow-scripts allow-modal""#);
    assert_eq!(sandbox, "allow-scripts");
    assert_eq!(ae1064.len(), 1, "{}", sink.to_text());
    assert!(
        ae1064[0].contains("'allow-modal'") && ae1064[0].contains("written as 'allow-scripts'"),
        "{}",
        ae1064[0]
    );
    let d = sink.diagnostics().iter().find(|d| d.code == "AE1064").unwrap();
    assert_eq!(d.severity, aether_web_ssr::DiagnosticSeverity::Error);
    assert_eq!(d.title, DiagnosticCode::UnknownSandboxToken.default_title());
    assert!(d.suggested_fix.as_deref().unwrap_or("").contains("allow-modals"), "{d:?}");
    assert_eq!(d.span.line, 2, "{:?}", d.span);
    assert!(d.span.snippet.contains("sandbox=\"allow-scripts allow-modal\""), "{:?}", d.span);

    let (sandbox, ae1064, _) = compile(r#"sandbox="allow-scripst""#);
    assert!(sandbox.is_empty(), "{sandbox}");
    assert_eq!(ae1064.len(), 1);
    assert!(
        ae1064[0].contains("'allow-scripst'") && ae1064[0].contains("default sandbox applies"),
        "{}",
        ae1064[0]
    );

    let (sandbox, ae1064, _) = compile("sandbox");
    assert!(sandbox.is_empty(), "{sandbox}");
    assert_eq!(ae1064.len(), 1);
    assert!(ae1064[0].contains("'true'"), "{}", ae1064[0]);

    let (sandbox, ae1064, _) = compile(r#"sandbox="  ""#);
    assert!(sandbox.is_empty(), "{sandbox}");
    assert_eq!(ae1064.len(), 1);
    assert!(ae1064[0].contains("names no token"), "{}", ae1064[0]);

    let err = compile_tsx_to_protobuf_with_profile(
        "export default function App() {\n    return <iframe id=\"f\" src=\"https://example.com/embed\" sandbox=\"allow-scripst\" />;\n}\n",
        CompilerProfile::Parity,
    )
    .expect_err("an unknown sandbox token aborts parity");
    assert!(err.contains("error[AE1064]"), "{err}");
}

#[test]
fn details_dialog_progress_and_meter_lower_to_typed_fields() {
    let tsx = r#"
            import Aether, { details, summary, dialog, progress, meter } from 'aetherux';

            export default function InteractiveDemo() {
                return (
                    <Box id="root">
                        <details id="det1" open={true}>
                            <summary id="sum1">Section Summary</summary>
                            <Text>Detailed content inside</Text>
                        </details>
                        <dialog id="dlg1" open={true} modal={true} dismissible={true} backdropBlur={8}>
                            <Text>Modal Dialog</Text>
                        </dialog>
                        <progress id="prog1" value={0.75} max={1.0} />
                        <meter id="met1" value={85} min={0} max={100} low={30} high={70} optimum={80} />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 4);

    let det = root.children().get(0).unwrap();
    assert_eq!(det.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(det.a11y_role().to_str().unwrap(), "group");
    // Tier 12: `open` is a typed field now, not a passthrough key.
    assert!(det.has_details_open());
    assert!(det.details_open());
    assert!(!det.html_passthrough().contains_key("open"));
    assert!(!det.component_props().contains_key("open"));

    let sum = det.children().get(0).unwrap();
    assert_eq!(sum.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(sum.a11y_role().to_str().unwrap(), "button");

    let dlg = root.children().get(1).unwrap();
    assert_eq!(dlg.r#type(), layout_rust_proto::NodeType::Dialog);
    assert!(dlg.dialog_modal());
    assert!(dlg.dialog_dismissible());
    assert_eq!(dlg.dialog_backdrop_blur(), 8);

    let prog = root.children().get(2).unwrap();
    assert_eq!(prog.r#type(), layout_rust_proto::NodeType::Progress);
    assert_eq!(prog.a11y_role().to_str().unwrap(), "progressbar");
    assert!(prog.has_progress_value());
    assert_eq!(prog.progress_value(), 0.75);
    assert!(!prog.html_passthrough().contains_key("value"));
    assert!(prog.has_max_value());

    let met = root.children().get(3).unwrap();
    assert_eq!(met.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(met.a11y_role().to_str().unwrap(), "meter");
    assert!(met.has_progress_value());
    assert_eq!(met.progress_value(), 85.0);
    assert!(!met.html_passthrough().contains_key("value"));
    assert!(met.has_min_value());
    assert!(met.has_max_value());
    // Tier 12: the gauge bands are typed now. Values come from the JSX
    // above: low={30} high={70} optimum={80}.
    assert!(met.has_meter_thresholds());
    assert!(met.meter_thresholds().has_low());
    assert_eq!(met.meter_thresholds().low(), 30.0);
    assert!(met.meter_thresholds().has_high());
    assert_eq!(met.meter_thresholds().high(), 70.0);
    assert!(met.meter_thresholds().has_optimum());
    assert_eq!(met.meter_thresholds().optimum(), 80.0);
    for key in ["low", "high", "optimum"] {
        assert!(!met.html_passthrough().contains_key(key), "{} leaked into html_passthrough", key);
        assert!(!met.component_props().contains_key(key), "{} leaked into component_props", key);
    }
}

/// Every attribute that has a typed home must land in
/// that field and must be absent from BOTH untyped maps.
///
/// The "absent from both maps" half is the part that actually regresses:
/// writing the typed field while still inserting the passthrough key would
/// look correct in a field assertion and still ship two sources of truth.
#[test]
fn typed_attributes_are_absent_from_both_untyped_maps() {
    let tsx = r#"
            export default function Demo() {
                return (
                    <Box id="root">
                        <ol id="ol1" start="3" reversed type="I">
                            <li>One</li>
                        </ol>
                        <ul id="ul1" type="square">
                            <li>Bullet</li>
                        </ul>
                        <meter id="met1" value={5} low={2} high={8} optimum={6} />
                        <details id="det1" open={true}>
                            <summary>S</summary>
                        </details>
                        <input id="in1" type="email" name="email_field" form="signup_form" />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    let ol = root.children().get(0).unwrap();
    assert_eq!(ol.semantic_tag(), SemanticTag::Ol);
    assert!(ol.has_list_marker());
    assert_eq!(ol.list_marker().start(), 3);
    assert!(ol.list_marker().reversed());
    assert_eq!(ol.list_marker().style(), layout_rust_proto::ListMarkerStyle::UpperRoman);

    // <ul type="square"> takes the unordered vocabulary through the same arm.
    let ul = root.children().get(1).unwrap();
    assert_eq!(ul.semantic_tag(), SemanticTag::Ul);
    assert_eq!(ul.list_marker().style(), layout_rust_proto::ListMarkerStyle::Square);

    let met = root.children().get(2).unwrap();
    assert_eq!(met.meter_thresholds().low(), 2.0);
    assert_eq!(met.meter_thresholds().high(), 8.0);
    assert_eq!(met.meter_thresholds().optimum(), 6.0);

    let det = root.children().get(3).unwrap();
    assert!(det.details_open());

    // `name` and `form` had no match arm at all before Tier 12: they fell
    // to the catch-all and, being HTML attribute names, were routed to
    // html_passthrough and dropped on both mobile clients.
    let input = root.children().get(4).unwrap();
    assert_eq!(input.form_field_name().to_str().unwrap(), "email_field");
    assert_eq!(input.form_id().to_str().unwrap(), "signup_form");
    // The `type` disambiguation must not have disturbed input handling:
    // this node is not a list, so `type` still selects the input widget.
    assert_eq!(input.input_type(), InputType::Email);
    assert!(!input.has_list_marker(), "input must not acquire a list marker");

    let cases: [(&layout_rust_proto::UINodeView<'_>, &[&str]); 5] = [
        (&ol, &["start", "reversed", "type"]),
        (&ul, &["type"]),
        (&met, &["low", "high", "optimum"]),
        (&det, &["open"]),
        (&input, &["name", "form"]),
    ];
    for (node, keys) in cases {
        for key in keys {
            assert!(
                !node.html_passthrough().contains_key(*key),
                "'{}' still in html_passthrough on '{}'",
                key,
                node.id().to_str().unwrap_or("")
            );
            assert!(
                !node.component_props().contains_key(*key),
                "'{}' still in component_props on '{}'",
                key,
                node.id().to_str().unwrap_or("")
            );
        }
    }
}

/// HTML boolean attribute semantics.
///
/// In HTML `<details open>` is true because the attribute is PRESENT; the
/// value is irrelevant and only absence means false. A valueless JSX
/// attribute reaches `apply_attribute_kv` as the string "true" (the `None`
/// arm of `static_str_owned`) and an explicitly empty
/// one as "", so both have to be accepted.
#[test]
fn html_boolean_attribute_presence_means_true() {
    let tsx = r#"
            export default function Demo() {
                return (
                    <Box id="root">
                        <details id="bare" open>
                            <summary>Bare</summary>
                        </details>
                        <details id="empty" open="">
                            <summary>Empty</summary>
                        </details>
                        <details id="explicit_false" open={false}>
                            <summary>Closed</summary>
                        </details>
                        <details id="absent">
                            <summary>Absent</summary>
                        </details>
                        <ol id="rev_bare" reversed>
                            <li>x</li>
                        </ol>
                        <Box id="hidden_bare" hidden inert />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    // The headline case: `<details open>` with no value at all.
    let bare = root.children().get(0).unwrap();
    assert!(bare.has_details_open(), "bare `open` must set the field");
    assert!(bare.details_open(), "`<details open>` with no value must be true");

    let empty = root.children().get(1).unwrap();
    assert!(empty.details_open(), "`open=\"\"` must be true");

    // `open={false}` is the one spelling that means closed. It is still
    // explicitly present, so the optional field is set rather than absent:
    // that is what lets a client tell "author forced it closed" apart from
    // "author said nothing, element owns its own state".
    let explicit_false = root.children().get(2).unwrap();
    assert!(explicit_false.has_details_open());
    assert!(!explicit_false.details_open());

    // No attribute at all: the optional field stays absent.
    let absent = root.children().get(3).unwrap();
    assert!(!absent.has_details_open(), "absent `open` must leave the field unset");

    let rev_bare = root.children().get(4).unwrap();
    assert!(rev_bare.list_marker().reversed(), "bare `reversed` must be true");

    let hidden_bare = root.children().get(5).unwrap();
    assert!(hidden_bare.hidden(), "bare `hidden` must be true");
    assert!(hidden_bare.inert(), "bare `inert` must be true");
}

/// `hidden` is not `aria-hidden`.
///
/// They are different fields (146 vs 118) with different meanings, and
/// writing one must never write the other.
#[test]
fn hidden_and_a11y_hidden_never_write_each_other() {
    let tsx = r#"
            export default function Demo() {
                return (
                    <Box id="root">
                        <Box id="just_hidden" hidden />
                        <Box id="just_aria" a11yHidden={true} />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    let just_hidden = root.children().get(0).unwrap();
    assert!(just_hidden.hidden(), "HTML hidden must be set");
    assert!(!just_hidden.a11y_hidden(), "HTML hidden must NOT set aria-hidden");

    let just_aria = root.children().get(1).unwrap();
    assert!(just_aria.a11y_hidden(), "aria-hidden must be set");
    assert!(!just_aria.has_hidden(), "aria-hidden must NOT set HTML hidden");
}

/// The `type` disambiguation is scoped to list containers.
///
/// `<button type>` and `<input type>` share the attribute name with
/// `<ol type>`, and the list branch returns early, so this pins down that
/// the early return cannot swallow the other two meanings.
#[test]
fn type_disambiguation_is_scoped_to_list_containers() {
    let tsx = r#"
            export default function Demo() {
                return (
                    <Box id="root">
                        <button id="btn" type="submit">Go</button>
                        <input id="pw" type="password" />
                        <input id="odd" type="hidden" />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    let btn = root.children().get(0).unwrap();
    assert_eq!(btn.button_type(), layout_rust_proto::ButtonType::Submit);
    assert!(!btn.has_list_marker());

    let pw = root.children().get(1).unwrap();
    assert_eq!(pw.input_type(), InputType::Password);
    assert!(!pw.has_list_marker());

    // An input type with no native form still reaches the web through
    // html_passthrough (and is AE1049; `defects/input_type_values.tsx`).
    // A word outside HTML's vocabulary is AE1066 since 1.7
    // (`defects/enum_attribute_typo.tsx`).
    let odd = root.children().get(2).unwrap();
    assert_eq!(
        odd.html_passthrough().get("type").unwrap().string_value().to_str().unwrap(),
        "hidden"
    );
    assert!(!odd.has_list_marker());
}

/// A number that does not parse is `AE1066` (the attribute table, 5.3):
/// the field stays unset -- never written as something else, never
/// defaulted (D4) -- and the finding says what the attribute takes. Before
/// the table an *attribute* number that did not parse was dropped without a
/// word, and `minlength` pushed a validation rule quoting the text. (A word
/// outside an enum's vocabulary has been AE1066 since 1.7, a style value
/// AE1067/AE1068 since 1.15.)
#[test]
fn unparseable_typed_attribute_numbers_are_ae1066_and_not_written() {
    let tsx = r#"
            export default function Demo() {
                return (
                    <Box id="root">
                        <ol id="bad_start" start="not-a-number">
                            <li>x</li>
                        </ol>
                        <meter id="bad_meter" value={1} low="very-low" />
                        <textarea id="bad_rows" rows="many" minLength="few" />
                        <ol id="zero_start" start="0">
                            <li>x</li>
                        </ol>
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb_bytes = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("numbers.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    )
    .expect("permissive compiles through errors");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    let bad_start = root.children().get(0).unwrap();
    assert!(!bad_start.list_marker().has_start(), "non-numeric start must not be written");

    let bad_meter = root.children().get(1).unwrap();
    assert!(!bad_meter.meter_thresholds().has_low(), "non-numeric low must not be written");

    let bad_rows = root.children().get(2).unwrap();
    assert_eq!(bad_rows.visible_line_count(), 0, "non-numeric rows must not be written");
    assert_eq!(bad_rows.min_length(), 0);
    assert!(bad_rows.validation_rules().is_empty(), "a minlength that is not a number is no rule");

    // `start="0"` is a real value, not a missing one. This is why the proto
    // field is `optional`: 0 must stay distinguishable from unset.
    let zero_start = root.children().get(3).unwrap();
    assert!(zero_start.list_marker().has_start());
    assert_eq!(zero_start.list_marker().start(), 0);

    let ae1066: Vec<String> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1066")
        .map(|d| d.message.clone())
        .collect();
    assert_eq!(
        ae1066,
        [
            "`start=\"not-a-number\"` is not a value `start` takes; the values are whole numbers.",
            "`low=\"very-low\"` is not a value `low` takes; the values are numbers.",
            "`rows=\"many\"` is not a value `rows` takes; the values are whole numbers.",
            "`minlength=\"few\"` is not a value `minlength` takes; the values are whole numbers.",
        ],
        "{}",
        sink.to_text()
    );
    let d = sink.diagnostics().iter().find(|d| d.code == "AE1066").unwrap();
    assert_eq!(d.severity, aether_web_ssr::DiagnosticSeverity::Error);
    assert!(d.span.snippet.contains("start=\"not-a-number\""), "{:?}", d.span);

    let err = compile_tsx_to_protobuf_with_profile(
        "export default function App() {\n    return <textarea id=\"t\" rows=\"many\" />;\n}\n",
        CompilerProfile::Parity,
    )
    .expect_err("a number that does not parse aborts parity");
    assert!(err.contains("error[AE1066]"), "{err}");
}

/// Typed scalar props land on their proto fields, while an attribute with
/// no typed arm (`text` on `<Text>`) still reaches `component_props` and
/// must NOT be mirrored into `html_passthrough`.
#[test]
fn test_typed_scalar_props_and_component_prop_fallback() {
    let tsx = r#"
            export default function Demo() {
                return (
                    <Box id="root">
                        <ProgressBar id="prog" value={42.5} max={100} />
                        <Image id="img" src="/thumb.jpg" fullResUrl="/full.jpg" />
                        <Box id="card" sharedElement="hero-card" />
                        <Text id="txt" text="custom-prop">Hello</Text>
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 4);

    let prog = root.children().get(0).unwrap();
    assert_eq!(prog.r#type(), layout_rust_proto::NodeType::Progress);
    assert!(prog.has_progress_value());
    assert_eq!(prog.progress_value(), 42.5);

    let img = root.children().get(1).unwrap();
    assert_eq!(img.image_full_res_url().to_str().unwrap(), "/full.jpg");

    let card = root.children().get(2).unwrap();
    assert_eq!(card.shared_element_tag().to_str().unwrap(), "hero-card");

    let txt = root.children().get(3).unwrap();
    assert_eq!(txt.text_value().to_str().unwrap(), "Hello");
    assert!(txt.component_props().contains_key("text"));
    assert!(!txt.html_passthrough().contains_key("text"));
}

#[test]
fn test_text_prop_on_text_node_renders_with_parity() {
    let tsx = r#"
            export default function TextPropDemo() {
                return (
                    <Box id="root">
                        <Text id="t1" text="Hello from prop" />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let t1 = screen.root().children().get(0).unwrap();
    // `text` attribute is an author prop, routed strictly to component_props and not text_value or
    // html_passthrough
    assert_eq!(t1.text_value().to_str().unwrap(), "");
    assert!(t1.component_props().contains_key("text"));
    assert_eq!(
        t1.component_props().get("text").unwrap().string_value().to_str().unwrap(),
        "Hello from prop"
    );
}

#[test]
fn test_scalar_options_become_one_choice_and_are_graded() {
    // A delimited string is ambiguous, so it is taken whole and warned
    // about. Splitting it would turn "Philadelphia, PA" into two cities
    // with no way for the author to notice.
    let tsx = r#"
            export default function Delimited() {
                return (
                    <Box id="root">
                        <SegmentedControl id="seg" options="Daily,Weekly" />
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let bytes = compile_tsx_with_sink(tsx, Path::new("delimited.tsx"), &mut sink)
        .expect("Compilation failed");
    let screen = UIScreen::parse(&bytes).expect("Protobuf parse failed");
    let seg = screen.root().children().get(0).unwrap();
    let labels: Vec<&str> =
        seg.select_options().iter().map(|o| o.label().to_str().unwrap()).collect();
    assert_eq!(labels, vec!["Daily,Weekly"]);
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1042"));
    assert_eq!(sink.warning_count(), 1);
    assert_eq!(sink.error_count(), 0);

    // The same source must fail a strict build, which is what makes the
    // warning more than decoration.
    let mut strict_sink = aether_web_ssr::DiagnosticSink::new();
    assert!(compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("delimited.tsx"),
        &mut strict_sink,
        CompilerProfile::Strict,
    )
    .is_err());

    // An undelimited string says exactly what it means. It earns advice,
    // not a warning, and must not fail a strict build.
    let plain = r#"
            export default function Plain() {
                return (
                    <Box id="root">
                        <SegmentedControl id="seg" options="Daily" />
                    </Box>
                );
            }
        "#;
    let mut plain_sink = aether_web_ssr::DiagnosticSink::new();
    let plain_bytes = compile_tsx_with_sink_and_profile(
        plain,
        Path::new("plain.tsx"),
        &mut plain_sink,
        CompilerProfile::Strict,
    )
    .expect("A plain string must not fail a strict build");
    let plain_screen = UIScreen::parse(&plain_bytes).expect("Protobuf parse failed");
    let plain_seg = plain_screen.root().children().get(0).unwrap();
    let plain_labels: Vec<&str> =
        plain_seg.select_options().iter().map(|o| o.label().to_str().unwrap()).collect();
    assert_eq!(plain_labels, vec!["Daily"]);
    assert!(plain_sink.diagnostics().iter().any(|d| d.code == "AE1043"));
    assert_eq!(plain_sink.warning_count(), 0);
    assert_eq!(plain_sink.error_count(), 0);
}

/// Collects every `custom_properties` key in the tree, depth-first.
fn collect_custom_property_keys(node: &layout_rust_proto::UINodeView<'_>, out: &mut Vec<String>) {
    for (k, _) in node.html_passthrough().iter() {
        out.push(k.to_str().unwrap_or("").to_string());
    }
    for (k, _) in node.component_props().iter() {
        out.push(k.to_str().unwrap_or("").to_string());
    }
    for child in node.children().iter() {
        collect_custom_property_keys(&child, out);
    }
}

/// Finds the first node of a given type, depth-first.
fn find_first_of_type<'a>(
    node: &layout_rust_proto::UINodeView<'a>,
    want: NodeType,
) -> Option<layout_rust_proto::UINodeView<'a>> {
    if node.r#type() == want {
        return Some(*node);
    }
    for child in node.children().iter() {
        if let Some(found) = find_first_of_type(&child, want) {
            return Some(found);
        }
    }
    None
}

/// An attribute that has a strongly typed field must
/// land in that field and *only* there.
///
/// `custom_properties` exists for attributes with no typed equivalent. When
/// a typed field is also shadowed by a map entry, every consumer has to
/// decide which one wins, and three clients will not decide it alike.
/// This test fails if any input/form attribute is written to both.
#[test]
fn input_attributes_are_typed_and_not_duplicated() {
    let tsx = r#"
            export default function FormScreen() {
                return (
                    <form>
                        <input
                            type="email"
                            placeholder="you@example.com"
                            disabled
                            readOnly
                            autoFocus
                            autoComplete="email"
                            spellCheck="false"
                            autoCapitalize="none"
                            step="5"
                            required
                            minlength="3"
                            maxlength="64"
                        />
                        <textarea rows="4" cols="30" wrap="soft" />
                        <label for="email-field">Email</label>
                    </form>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    let input = find_first_of_type(&root, NodeType::Input)
        .expect("expected an Input node in the compiled tree");

    // 1. The typed fields must actually be populated.
    assert_eq!(input.input_type(), layout_rust_proto::InputType::Email);
    assert_eq!(input.input_placeholder().to_str().unwrap(), "you@example.com");
    assert!(input.disabled(), "disabled should set the typed field");
    assert!(input.read_only(), "readOnly should set the typed field");
    assert!(input.auto_focus(), "autoFocus should set the typed field");
    assert_eq!(input.autofill_hint().to_str().unwrap(), "email");
    // `spell_check` is proto3 `optional`: unset must be distinguishable
    // from an explicit false, so presence is asserted separately.
    assert!(input.has_spell_check(), "spellCheck should be present");
    assert!(!input.spell_check(), "spellCheck=\"false\" should be false");
    assert_eq!(input.text_capitalization(), layout_rust_proto::TextCapitalization::None);
    assert_eq!(input.value_step(), 5.0);

    // 2. No attribute with a typed field may also appear in the string map. Every key below is one
    //    the compiler used to dual-write.
    let mut keys = Vec::new();
    collect_custom_property_keys(&root, &mut keys);

    const MUST_NOT_BE_IN_CUSTOM_PROPERTIES: &[&str] = &[
        // slice 1: promoted from custom_properties to typed fields
        "disabled",
        "checked",
        "readonly",
        "readOnly",
        "type",
        "step",
        "autofocus",
        "autoFocus",
        "autocomplete",
        "autoComplete",
        "spellcheck",
        "spellCheck",
        "autocapitalize",
        "autoCapitalize",
        "for",
        "htmlFor",
        "rows",
        "cols",
        "wrap",
        "stateKey",
        // slice 1: previously dual-written alongside a typed field
        "placeholder",
        "required",
        "pattern",
        "min",
        "max",
        "minlength",
        "maxlength",
    ];

    let leaked: Vec<&String> =
        keys.iter().filter(|k| MUST_NOT_BE_IN_CUSTOM_PROPERTIES.contains(&k.as_str())).collect();
    assert!(
        leaked.is_empty(),
        "these attributes have typed proto fields but were also written \
             into custom_properties: {:?}. A typed field must never be \
             shadowed by a string-map entry.",
        leaked
    );
}

/// The same rule for the media playback and resource fetching family:
/// typed field or map entry, never both.
#[test]
fn media_attributes_are_typed_and_not_duplicated() {
    let tsx = r#"
            export default function MediaScreen() {
                return (
                    <div>
                        <img
                            src="/hero.jpg"
                            alt="Hero"
                            srcset="/hero-2x.jpg 2x"
                            sizes="100vw"
                            priority
                            blurDataURL="data:image/png;base64,AAAA"
                            loading="lazy"
                            fetchpriority="high"
                            crossorigin="anonymous"
                            referrerpolicy="no-referrer"
                        />
                        <video
                            src="/movie.mp4"
                            poster="/thumb.jpg"
                            autoplay
                            loop
                            muted
                            controls
                            playsinline
                            preload="metadata"
                            objectFit="cover"
                        />
                    </div>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    let img = find_first_of_type(&root, NodeType::Image)
        .expect("expected an Image node in the compiled tree");
    assert_eq!(img.image_alt().to_str().unwrap(), "Hero");
    assert_eq!(img.image_srcset().to_str().unwrap(), "/hero-2x.jpg 2x");
    assert_eq!(img.image_sizes().to_str().unwrap(), "100vw");
    assert!(img.image_priority(), "valueless `priority` means true");
    assert_eq!(img.image_placeholder().to_str().unwrap(), "data:image/png;base64,AAAA");
    assert_eq!(img.loading_strategy(), layout_rust_proto::LoadingStrategy::Lazy);
    assert_eq!(img.fetch_priority(), layout_rust_proto::FetchPriority::High);
    assert_eq!(img.cross_origin_mode(), layout_rust_proto::CrossOriginMode::Anonymous);
    assert_eq!(img.referrer_policy(), layout_rust_proto::ReferrerPolicy::NoReferrer);

    let video = find_first_of_type(&root, NodeType::Video)
        .expect("expected a Video node in the compiled tree");
    assert_eq!(video.media_poster().to_str().unwrap(), "/thumb.jpg");
    assert!(video.media_auto_play());
    assert!(video.media_loop());
    assert!(video.media_muted());
    assert_eq!(video.media_object_fit().to_str().unwrap(), "cover");
    assert_eq!(video.media_preload(), layout_rust_proto::MediaPreload::Metadata);
    // `media_controls_visible` and `plays_inline` are proto3 `optional`:
    // unset means "platform default", which both web and mobile read as
    // true, so an explicit false has to be distinguishable from silence.
    assert!(video.has_media_controls_visible(), "authoring `controls` must mark the field present");
    assert!(video.media_controls_visible());
    assert!(video.has_plays_inline());
    assert!(video.plays_inline());

    let mut keys = Vec::new();
    collect_custom_property_keys(&root, &mut keys);

    const MUST_NOT_BE_IN_CUSTOM_PROPERTIES: &[&str] = &[
        // slice 2: promoted from custom_properties to typed fields
        "controls",
        "playsinline",
        "loading",
        "preload",
        "crossorigin",
        "referrerpolicy",
        "fetchpriority",
        // slice 2: previously dual-written alongside a typed field
        "alt",
        "priority",
        "blurDataURL",
        "srcset",
        "sizes",
        "poster",
        "autoplay",
        "loop",
        "muted",
        "objectFit",
        "srcdoc",
        "html_source",
    ];

    let leaked: Vec<&String> =
        keys.iter().filter(|k| MUST_NOT_BE_IN_CUSTOM_PROPERTIES.contains(&k.as_str())).collect();
    assert!(
        leaked.is_empty(),
        "these attributes have typed proto fields but were also written \
             into custom_properties: {:?}. A typed field must never be \
             shadowed by a string-map entry.",
        leaked
    );
}

/// `srcdoc` reaches `html_source` through six separate lowering paths.
/// This pins the two that are easiest to regress: a static attribute and
/// a static child.
#[test]
fn html_source_is_typed_only() {
    let tsx = r#"
            export default function EmbedScreen() {
                return (
                    <div>
                        <Html srcdoc={"<p>attribute</p>"} />
                        <Html>{"<p>child</p>"}</Html>
                    </div>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    let html = find_first_of_type(&root, NodeType::Html)
        .expect("expected an Html node in the compiled tree");
    assert!(
        html.html_source().to_str().unwrap().contains("attribute"),
        "srcdoc should populate the typed html_source field"
    );

    let mut keys = Vec::new();
    collect_custom_property_keys(&root, &mut keys);
    assert!(
        !keys.iter().any(|k| k == "srcdoc" || k == "html_source"),
        "html_source must not be shadowed by a custom property: {:?}",
        keys
    );
}

/// The navigation/link family is typed, and none of it is
/// duplicated into `custom_properties`.
///
/// The bare-attribute cases carry most of the risk here. `download` has no
/// value of its own -- presence is the whole signal -- so it is modelled as
/// an `optional string` whose empty value still means "download this". A
/// bare `prefetch` likewise has to resolve to a concrete strategy rather
/// than being read as UNSPECIFIED, which would mean "use the app default".
#[test]
fn link_attributes_are_typed_and_not_duplicated() {
    let tsx = r#"
            export default function LinkScreen() {
                return (
                    <Box>
                        <a href="/report.pdf" download>Bare</a>
                        <a href="/annual.pdf" download="annual-report.pdf">Named</a>
                        <a
                            href="/next"
                            target="_blank"
                            rel="noopener noreferrer"
                            prefetch
                            replace
                        >Next</a>
                    </Box>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 3);

    let bare_download = root.children().get(0).unwrap();
    assert!(
        bare_download.has_download_filename(),
        "a valueless `download` must still mark the field present"
    );
    assert_eq!(
        bare_download.download_filename().to_str().unwrap(),
        "",
        "a valueless `download` suggests no filename"
    );

    let named_download = root.children().get(1).unwrap();
    assert_eq!(named_download.download_filename().to_str().unwrap(), "annual-report.pdf");

    let link = root.children().get(2).unwrap();
    assert_eq!(link.target_context(), layout_rust_proto::TargetContext::New);
    assert_eq!(
        link.link_relations().to_str().unwrap(),
        "noopener noreferrer",
        "`rel` is carried verbatim; nothing downstream tokenizes it"
    );
    assert_eq!(
        link.prefetch_strategy(),
        layout_rust_proto::PrefetchStrategy::Viewport,
        "a valueless `prefetch` means viewport, not \"application default\""
    );
    assert!(link.replaces_history_entry());
    assert!(!link.has_download_filename(), "a link without `download` must leave the field absent");

    let mut keys = Vec::new();
    collect_custom_property_keys(&root, &mut keys);

    const MUST_NOT_BE_IN_CUSTOM_PROPERTIES: &[&str] =
        &["target", "rel", "download", "prefetch", "replace"];

    let leaked: Vec<&String> =
        keys.iter().filter(|k| MUST_NOT_BE_IN_CUSTOM_PROPERTIES.contains(&k.as_str())).collect();
    assert!(
        leaked.is_empty(),
        "these link attributes have typed proto fields but were also \
             written into custom_properties: {:?}. A typed field must never \
             be shadowed by a string-map entry.",
        leaked
    );
}

#[test]
fn test_two_way_binding_takes_only_a_setter_on_the_events_value() {
    let tsx = r#"
            export default function App() {
                const [q, setQ] = useState("");
                const [n, setN] = useState(0);
                const [on, setOn] = useState(false);
                const [t, setT] = useState("");
                return (
                    <VStack>
                        <input id="plain" value={q} onChange={(e) => setQ(e.target.value)} />
                        <input id="checked" type="checkbox" onChange={(ev) => setOn(ev.target.checked)} />
                        <TextInput id="text" value={t} onChangeText={(text) => setT(text)} />
                        <input id="computed" value={n} onChange={(e) => setN(e.target.value.length)} />
                        <input id="two" value={q} onChange={(e) => { setQ(e.target.value); setN(1); }} />
                    </VStack>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb =
        compile_tsx_with_sink(tsx, Path::new("twoway.tsx"), &mut sink).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let key_and_actions = |i: usize| {
        let node = root.children().get(i).unwrap();
        (node.input_state_key().to_str().unwrap().to_string(), node.actions().len())
    };
    // A setter on the event's value (for a value callback, on the
    // parameter itself) is the two-way binding, whatever the parameter
    // is called.
    assert_eq!(key_and_actions(0), ("q".to_string(), 0));
    assert_eq!(key_and_actions(1), ("on".to_string(), 0));
    assert_eq!(key_and_actions(2), ("t".to_string(), 0));
    // A setter on anything else is a handler: the shortcut used to take
    // any single argument, so the length was never computed...
    assert_eq!(key_and_actions(3), (String::new(), 1));
    assert_eq!(set_state_value_atoms(&root, 3), vec!["fn:size", "id:$event.value"]);
    // ...and a second statement was dropped with it. A handler that
    // stores the value first keeps the binding (native sync, and the
    // validation rules derived from the key) and is emitted whole too:
    // the runtime syncs the key before it runs the handler.
    assert_eq!(key_and_actions(4), ("q".to_string(), 1));
    assert_eq!(root.children().get(4).unwrap().actions().get(0).unwrap().commands().len(), 2);
}

/// A change handler binds a text control two-way only when the control's
/// `value` reads the state the handler writes (or there is no `value`). A
/// `value` computed from it -- an editor showing a template while its draft
/// is empty -- stays the control's one-way `value` binding and the handler
/// is an ordinary action on every edit (`onInput`, React's text `onChange`):
/// binding the control to the handler's key showed the empty draft instead
/// of the template. A plain read of another state keeps the binding to the
/// handler's state, as before, and is reported (`AE1105`); a fallback that
/// is itself state (`draft ?? saved`) is computed; a radio's `value` is its
/// choice, not its state, and so may be a checkbox's or radio's at run time.
#[test]
fn test_two_way_binding_needs_a_value_reading_the_handlers_state() {
    let tsx = r#"
            const TEMPLATE = '{"kind": "plan2d"}';
            export default function App() {
                const [customText, setCustomText] = useState("");
                const [dirty, setDirty] = useState(false);
                const [q, setQ] = useState("");
                const [a, setA] = useState("x");
                const [b, setB] = useState("");
                const [sel, setSel] = useState("one");
                const [kind] = useState("text");
                const [draft, setDraft] = useStorage();
                const editorValue = useMemo(() => (customText === "" ? TEMPLATE : customText), [customText]);
                return (
                    <VStack>
                        <textarea id="editor" value={editorValue} onChange={(e) => setCustomText(e.target.value)} />
                        <input id="leading" value={editorValue} onChange={(e) => { setCustomText(e.target.value); setDirty(true); }} />
                        <input id="same" value={q} onChange={(e) => setQ(e.target.value)} />
                        <input id="fallback" value={q ?? ""} onChange={(e) => { setQ(e.target.value); setDirty(true); }} />
                        <textarea id="nullish" value={q || ""} onChange={(e) => setQ(e.target.value)} />
                        <input id="novalue" onChange={(e) => setQ(e.target.value)} />
                        <input id="other" value={a} onChange={(e) => setB(e.target.value)} />
                        <input id="radio" type="radio" value="two" onChange={(e) => setSel(e.target.value)} />
                        <input id="radio_expr" type="radio" value={a} onChange={(e) => setSel(e.target.value)} />
                        <input id="dyn_type" type={kind} value={a} onChange={(e) => setSel(e.target.value)} />
                        <input id="state_fallback" value={q ?? a} onChange={(e) => setQ(e.target.value)} />
                        <input id="stored" value={draft} onChange={(e) => setDraft(e.target.value)} />
                        <TextInput id="bare" value={editorValue} onChangeText={setCustomText} />
                    </VStack>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb =
        compile_tsx_with_sink(tsx, Path::new("twoway.tsx"), &mut sink).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let node = |id: &str| {
        (0..root.children().len())
            .filter_map(|i| root.children().get(i))
            .find(|n| n.id() == id)
            .unwrap_or_else(|| panic!("no node `{id}`"))
    };
    let key = |id: &str| node(id).input_state_key().to_str().unwrap().to_string();
    let actions = |id: &str| node(id).actions().len();
    let has_value_binding = |id: &str| {
        node(id).state_bindings().iter().any(|b| {
            aether_style_kv::effective_binding_field(b)
                == Some(layout_rust_proto::BindingField::Value)
        })
    };

    // The editor: one-way value, the handler an action writing the draft on
    // every edit.
    for id in ["editor", "leading", "state_fallback", "bare"] {
        assert_eq!(key(id), "", "`{id}` must not bind to the handler's state");
        assert!(has_value_binding(id), "`{id}` keeps its computed value");
        assert_eq!(actions(id), 1, "`{id}` runs its handler");
    }
    for id in ["editor", "leading", "state_fallback"] {
        assert_eq!(node(id).actions().get(0).unwrap().trigger(), "onInput", "`{id}`");
    }
    assert_eq!(set_state_value_atoms(&root, 0), vec!["id:$event.value"]);
    // The same state, with or without a fallback for a missing value, or no
    // value at all: bound two-way as before.
    assert_eq!((key("same"), actions("same")), ("q".to_string(), 0));
    assert_eq!((key("fallback"), actions("fallback")), ("q".to_string(), 1));
    assert_eq!((key("nullish"), actions("nullish")), ("q".to_string(), 0));
    assert_eq!((key("novalue"), actions("novalue")), ("q".to_string(), 0));
    assert_eq!((key("stored"), actions("stored")), ("storage.draft".to_string(), 0));
    assert!(has_value_binding("same"), "the bound control keeps its `value` binding");
    // A plain read of other state: still bound to `b`, as before, and reported.
    assert_eq!((key("other"), actions("other")), ("b".to_string(), 0));
    // Radios, and a `type` known only at run time, keep their binding.
    assert_eq!(key("radio"), "sel");
    assert_eq!(key("radio_expr"), "sel");
    assert_eq!(key("dyn_type"), "sel");

    let reported: Vec<&str> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1105")
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(reported.len(), 1, "{:?}", sink.diagnostics());
    assert!(
        reported[0].contains("reads state `a`") && reported[0].contains("writes state `b`"),
        "{reported:?}"
    );
}

/// In a lean build (no script module to run them in); with one they run as
/// JavaScript, like every binding CEL cannot express.
#[test]
fn test_regex_flags_and_regex_values_are_refused_not_dropped() {
    let tsx = r#"
            export default function App() {
                const [name, setName] = useState("");
                const RE = /^a/;
                return (
                    <VStack>
                        <Text>{/^ab+c/g.test(name) ? "yes" : "no"}</Text>
                        <Text>{/^ab+c/i.test(name) ? "yes" : "no"}</Text>
                        <Text>{name.split(/x/g)}</Text>
                        <Text>{new RegExp("^a").test(name) ? "yes" : "no"}</Text>
                        <Text>{new RegExp("^a", "im").test(name) ? "yes" : "no"}</Text>
                        <Text>{RE.test(name) ? "yes" : "no"}</Text>
                    </VStack>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_profile_and_scripting(
        tsx,
        Path::new("re.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
        false,
    )
    .expect("permissive builds ship");
    let messages: Vec<String> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1058")
        .map(|d| d.message.clone())
        .collect();
    assert_eq!(messages.len(), 3, "{messages:?}");
    for expected in [
        "the regular-expression flag `i`",
        "a regular expression outside a `.test()` call",
        "the regular-expression flags `im`",
    ] {
        assert!(messages.iter().any(|m| m.contains(expected)), "no {expected:?} in {messages:?}");
    }
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let text = |i: usize| binding_atoms(&root.children().get(i).unwrap(), "value");
    // `g` changes nothing about a single `.test()` and is dropped; a
    // constant regex and `new RegExp(pattern)` are patterns too.
    let matches = |pattern: &str| {
        vec![
            "fn:_?_:_".to_string(),
            "fn:matches".to_string(),
            "id:name".to_string(),
            format!("str:{pattern}"),
            "str:yes".to_string(),
            "str:no".to_string(),
        ]
    };
    assert_eq!(text(0), matches("^ab+c"));
    assert_eq!(text(3), matches("^a"));
    assert_eq!(text(5), matches("^a"));
    // The rest ship the placeholder, reported above -- never a pattern
    // with its flags silently lost or a regex as a plain string.
    for i in [1, 2, 4] {
        assert!(text(i).iter().any(|a| a == "id:unknown"), "{:?}", text(i));
    }
}

#[test]
fn test_boolean_attribute_truthiness_follows_html_presence() {
    let disabled = |attrs: &str| compile_root(&format!("<input {attrs} />")).root().disabled();
    // HTML presence: any spelling that is not an explicit veto is true.
    assert!(disabled("disabled"));
    assert!(disabled(r#"disabled="""#));
    assert!(disabled(r#"disabled="disabled""#), "was false: only \"true\"/\"\" counted");
    assert!(disabled(r#"disabled="true""#));
    assert!(disabled("disabled={1}"));
    // The vetoes a JSX author writes when they mean "off".
    assert!(!disabled(r#"disabled="false""#));
    assert!(!disabled(r#"disabled="FALSE""#));
    assert!(!disabled(r#"disabled="0""#));
    assert!(!disabled("disabled={false}"));
    assert!(!disabled("disabled={0}"));

    // `aria-invalid` accepts "grammar"/"spelling" as well as "true".
    assert!(compile_root(r#"<input aria-invalid="grammar" />"#).root().a11y_invalid());
    assert!(!compile_root(r#"<input aria-invalid="false" />"#).root().a11y_invalid());
    // Enumerated attributes keep their extra tokens.
    assert!(!compile_root(r#"<input autoCorrect="off" />"#).root().auto_correct());
    assert!(compile_root(r#"<input autoCorrect="on" />"#).root().auto_correct());
    assert!(!compile_root(r#"<div draggable="auto" />"#).root().draggable());
    assert!(compile_root("<div draggable />").root().draggable());

    // `<img alt>` is the decorative-image idiom, not the text "true".
    assert_eq!(compile_root(r#"<img src="a.png" alt />"#).root().image_alt().to_str().unwrap(), "");
    assert_eq!(
        compile_root(r#"<img src="a.png" alt="Photo" />"#).root().image_alt().to_str().unwrap(),
        "Photo"
    );

    // `secureTextEntry="false"` used to be a password field.
    let input_type =
        |attrs: &str| compile_root(&format!("<TextInput {attrs} />")).root().input_type();
    assert_eq!(input_type("secureTextEntry"), InputType::Password);
    assert_eq!(input_type("secureTextEntry={true}"), InputType::Password);
    assert_ne!(input_type(r#"secureTextEntry="false""#), InputType::Password);
    assert_ne!(input_type("secureTextEntry={false}"), InputType::Password);

    // `<Dialog open="true">` used to set `<details open>` on the dialog.
    let dialog = compile_root(r#"<Dialog open="true"><Text>Hi</Text></Dialog>"#);
    assert_eq!(dialog.root().dialog_visible_key().to_str().unwrap(), "true");
    assert!(!dialog.root().has_details_open());
    let closed = compile_root(r#"<Dialog open="false"><Text>Hi</Text></Dialog>"#);
    assert_eq!(closed.root().dialog_visible_key().to_str().unwrap(), "false");
    // A non-token string names the state key, like `open={isOpen}` does.
    let keyed = compile_root(r#"<Dialog open="isOpen"><Text>Hi</Text></Dialog>"#);
    assert_eq!(keyed.root().dialog_visible_key().to_str().unwrap(), "isOpen");
    assert!(!keyed.root().has_details_open());
    let bound = compile_root("<Dialog open={isOpen}><Text>Hi</Text></Dialog>");
    assert_eq!(bound.root().dialog_visible_key().to_str().unwrap(), "isOpen");
}

#[test]
fn test_event_handler_names_need_a_capital_letter() {
    assert!(is_event_handler_name("onClick") && is_event_handler_name("onEndReached"));
    assert!(
        !is_event_handler_name("online")
            && !is_event_handler_name("onward")
            && !is_event_handler_name("on")
    );
    let tsx = r#"
            export default function App() {
                const [n, setN] = useState(0);
                const [isOnline, setOnline] = useState(true);
                return (
                    <VStack>
                        <Box online={isOnline} onward={n > 1} onTap={() => setN(n + 1)} />
                    </VStack>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let node = root.children().get(0).unwrap();
    // `online`/`onward` must not become Actions with triggers "online"/"onward".
    // (`once` is a visibility option, `finish_visibility_actions`.)
    let triggers: Vec<String> =
        node.actions().iter().map(|a| a.trigger().to_str().unwrap().to_string()).collect();
    assert_eq!(triggers, vec!["onTap".to_string()], "{triggers:?}");
    let mut bound: Vec<String> = node
        .state_bindings()
        .iter()
        .map(|b| aether_style_kv::effective_binding_key(b).to_string())
        .collect();
    bound.sort();
    assert_eq!(bound, vec!["online".to_string(), "onward".to_string()]);
}

#[test]
fn test_typed_drag_keys_keep_the_rest_of_the_gesture_config() {
    let tsx = r#"
            export default function App() {
                const [n, setN] = useState(0);
                return <Box onLongPress={() => setN(n + 1)} dragXKey="dragX" dragYKey="dragY" />;
            }
        "#;
    // `onDrag="dragX"` used to set the key as a side effect of a string
    // handler; text is AE1011 now, and the typed attributes name the keys.
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("drag.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let gesture = screen.root().gesture();
    assert_eq!(gesture.drag_x_key().to_str().unwrap(), "dragX");
    assert_eq!(gesture.drag_y_key().to_str().unwrap(), "dragY");
    assert!(gesture.on_long_press().is_empty(), "{gesture:?}");
    assert!(screen.root().actions().iter().any(|a| a.trigger().to_str().unwrap() == "onLongPress"));
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1011"), "{}", sink.to_text());
}

#[test]
fn test_validation_messages_take_the_title_in_either_order() {
    let rules = |attrs: &str| -> Vec<(String, String)> {
        let screen = compile_root(&format!("<input {attrs} />"));
        screen
            .root()
            .validation_rules()
            .iter()
            .map(|r| {
                (
                    r.rule_type().to_str().unwrap().to_string(),
                    r.error_message().to_str().unwrap().to_string(),
                )
            })
            .collect()
    };
    let named = vec![("required".to_string(), "Name".to_string())];
    assert_eq!(rules(r#"title="Name" required"#), named);
    // `required` before `title` used to keep "This field is required":
    // the string-literal title returns early in `apply_attribute` and never
    // reached the arm that rewrote earlier rules.
    assert_eq!(rules(r#"required title="Name""#), named);
    assert_eq!(rules("required"), vec![("required".to_string(), String::new())]);
    // An author's own message is never replaced.
    assert_eq!(
        rules(r#"required="Enter a name" title="Name""#),
        vec![("required".to_string(), "Enter a name".to_string())]
    );
    // `required="false"` used to add a rule whose message was "false".
    assert!(rules(r#"required="false""#).is_empty());
    assert!(rules("required={false}").is_empty());
    // Rules come out in HTML's ValidityState order whatever the attribute
    // order, so the first failing rule of an empty field is `required`.
    let ordered = vec![
        ("required".to_string(), "Name".to_string()),
        ("pattern".to_string(), "Name".to_string()),
        ("min".to_string(), String::new()),
        ("max".to_string(), String::new()),
    ];
    assert_eq!(rules(r#"max="9" pattern="[a-z]+" min="1" required title="Name""#), ordered);
    assert_eq!(rules(r#"title="Name" required min="1" pattern="[a-z]+" max="9""#), ordered);
}

/// Every pair of attributes from the list compiles to the same screen in
/// both orders. This is the property the title/required fix restores; the
/// list is meant to grow whenever an arm starts reading another arm's
/// output.
#[test]
fn test_attribute_pairs_compile_identically_in_both_orders() {
    use protobuf::message_eq;
    const ATTRS: &[&str] = &[
        "required",
        r#"title="Name""#,
        r#"pattern="[a-z]+""#,
        "disabled",
        r#"placeholder="Type here""#,
        r#"value="v""#,
        "maxLength={5}",
        "minLength={2}",
        r#"type="email""#,
        r#"id="field""#,
        r#"className="a""#,
        "autoFocus",
        "readOnly",
        r#"name="n""#,
        r#"aria-label="Label""#,
        "hidden",
        "tabIndex={2}",
        r#"min="1""#,
        r#"max="9""#,
        r#"inputMode="numeric""#,
        r#"data-testid="t""#,
    ];
    let mut failures = Vec::new();
    for (i, a) in ATTRS.iter().enumerate() {
        for b in &ATTRS[i + 1..] {
            let ab = compile_root(&format!("<Box><input {a} {b} /></Box>"));
            let ba = compile_root(&format!("<Box><input {b} {a} /></Box>"));
            if !message_eq(&ab, &ba) {
                let (ab, ba) = (format!("{:?}", ab.root()), format!("{:?}", ba.root()));
                let first_diff = ab.lines().zip(ba.lines()).find(|(x, y)| x != y);
                failures.push(format!("`{a} {b}` != `{b} {a}`: first difference {first_diff:?}"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} order-dependent pair(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn test_table_cell_info_and_language_tag() {
    let tsx = r#"
            export default function TableDemo() {
                return (
                    <Box id="root" lang="fr">
                        <table id="tbl">
                            <thead>
                                <tr id="r1">
                                    <th id="h1" scope="col" colSpan={2} headers="hdr1 hdr2" abbr="Qtr">Quarter</th>
                                    <th id="h2" scope="rowgroup" rowSpan={3}>Summary</th>
                                </tr>
                            </thead>
                            <tbody>
                                <tr id="r2">
                                    <td id="d1" colSpan={2} rowSpan={1} headers="h1">Data 1</td>
                                </tr>
                            </tbody>
                        </table>
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    assert_eq!(screen.language_tag().to_str().unwrap(), "fr");
    let root = screen.root();
    assert_eq!(root.language_tag().to_str().unwrap(), "fr");
    assert!(
        !root.html_passthrough().contains_key("lang")
            && !root.component_props().contains_key("lang")
    );

    let tbl = root.children().get(0).unwrap();
    let thead = tbl.children().get(0).unwrap();
    let r1 = thead.children().get(0).unwrap();
    let h1 = r1.children().get(0).unwrap();
    assert!(h1.has_table_cell());
    let tc1 = h1.table_cell();
    assert_eq!(tc1.scope(), layout_rust_proto::TableHeaderScope::Col);
    assert_eq!(tc1.column_span(), 2);
    assert_eq!(tc1.abbreviation().to_str().unwrap(), "Qtr");
    let h1_headers: Vec<&str> = tc1.header_ids().iter().map(|s| s.to_str().unwrap()).collect();
    assert_eq!(h1_headers, vec!["hdr1", "hdr2"]);
    assert_eq!(h1.a11y_role().to_str().unwrap(), "columnheader");
    assert!(
        !h1.html_passthrough().contains_key("scope") && !h1.component_props().contains_key("scope")
    );
    assert!(
        !h1.html_passthrough().contains_key("colspan")
            && !h1.component_props().contains_key("colspan")
    );
    assert!(
        !h1.html_passthrough().contains_key("headers")
            && !h1.component_props().contains_key("headers")
    );
    assert!(
        !h1.html_passthrough().contains_key("abbr") && !h1.component_props().contains_key("abbr")
    );

    let h2 = r1.children().get(1).unwrap();
    assert!(h2.has_table_cell());
    let tc2 = h2.table_cell();
    assert_eq!(tc2.scope(), layout_rust_proto::TableHeaderScope::RowGroup);
    assert_eq!(tc2.row_span(), 3);
    assert_eq!(h2.a11y_role().to_str().unwrap(), "rowheader");

    let tbody = tbl.children().get(1).unwrap();
    let r2 = tbody.children().get(0).unwrap();
    let d1 = r2.children().get(0).unwrap();
    assert!(d1.has_table_cell());
    let tc_d1 = d1.table_cell();
    assert_eq!(tc_d1.column_span(), 2);
    assert_eq!(tc_d1.row_span(), 1);
    let d1_headers: Vec<&str> = tc_d1.header_ids().iter().map(|s| s.to_str().unwrap()).collect();
    assert_eq!(d1_headers, vec!["h1"]);
}

#[test]
fn invalid_table_scope_and_span_are_warned_and_not_written() {
    let tsx = r#"
            export default function BadTable() {
                return (
                    <Box id="root">
                        <th id="h1" scope="invalid_scope" colSpan={0} rowSpan={-1}>Bad Scope and Spans</th>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let bytes = compile_tsx_with_sink(tsx, Path::new("bad_table.tsx"), &mut sink)
        .expect("Compilation should succeed in permissive mode");
    let screen = UIScreen::parse(&bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let th = root.children().get(0).unwrap();
    // An invalid scope or span is reported and not written: the cell keeps
    // no scope and no span (a reader treats an absent span as the HTML
    // default of 1). Asserted unconditionally -- a missing `table_cell`
    // reads as the same defaults, and must.
    assert_eq!(th.table_cell().scope(), layout_rust_proto::TableHeaderScope::Unspecified);
    assert_eq!(th.table_cell().column_span(), 0);
    assert_eq!(th.table_cell().row_span(), 0);

    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1045"));
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1046"));
    assert_eq!(sink.error_count(), 0);

    // Strict mode must fail on invalid scope/span
    let mut strict_sink = aether_web_ssr::DiagnosticSink::new();
    assert!(compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("bad_table.tsx"),
        &mut strict_sink,
        CompilerProfile::Strict,
    )
    .is_err());
}

#[test]
fn test_scroll_pagination_camera_gallery_debounce_typed_fields() {
    let tsx = r#"
            export default function Demo() {
                const [page, setPage] = useState(1);
                const [q, setQ] = useState("");
                return (
                    <Box id="root">
                        <ScrollView id="list"
                            onEndReached={() => setPage(page + 1)}
                            onEndReachedThreshold={0.4}
                            isLoadingKey="listBusy"
                            virtualized
                            itemHeight={56}
                            overscan={4}>
                            <Text text="row" />
                        </ScrollView>
                        <CameraView id="cam" facing="front" />
                        <Image id="img" src="/a.png" gallery="album1" />
                        <Input id="in" value={q} onChange={(e) => setQ(e.target.value)} syncDebounce={300} />
                        <ScrollView id="opt_out" virtualized={false} />
                        <ScrollView id="default_scroll" />
                    </Box>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();

    let list = root.children().get(0).unwrap();
    assert_eq!(list.r#type(), NodeType::ScrollView);
    assert!((list.scroll_end_reached_threshold() - 0.4).abs() < 1e-6);
    assert_eq!(list.scroll_is_loading_key().to_str().unwrap(), "listBusy");
    assert!(list.has_scroll_virtualized());
    assert!(list.scroll_virtualized());
    assert_eq!(list.scroll_item_height(), 56);
    assert_eq!(list.scroll_overscan_count(), 4);
    let end_action = list
        .actions()
        .iter()
        .find(|a| a.trigger().to_str().unwrap() == "onEndReached")
        .expect("onEndReached action present");
    assert_eq!(end_action.commands().get(0).unwrap().r#type(), CommandType::SetState);
    assert_eq!(
        end_action.commands().get(0).unwrap().set_state_params().key().to_str().unwrap(),
        "page"
    );
    assert!(list.scroll_on_end_reached().is_empty(), "{list:?}");
    assert!(list.component_props().get("onEndReached").is_none());
    assert!(list.component_props().get("itemHeight").is_none());
    assert!(list.component_props().get("virtualized").is_none());

    let opt_out = root.children().get(4).unwrap();
    assert!(opt_out.has_scroll_virtualized());
    assert!(!opt_out.scroll_virtualized());
    assert!(opt_out.component_props().get("virtualized").is_none());

    let default_scroll = root.children().get(5).unwrap();
    assert!(!default_scroll.has_scroll_virtualized());
    assert!(default_scroll.component_props().get("virtualized").is_none());

    let cam = root.children().get(1).unwrap();
    assert_eq!(cam.camera_facing(), layout_rust_proto::CameraFacing::Front);

    let img = root.children().get(2).unwrap();
    assert_eq!(img.image_gallery().to_str().unwrap(), "album1");
    assert!(img.component_props().get("gallery").is_none());

    let input = root.children().get(3).unwrap();
    assert_eq!(input.input_sync_debounce_ms(), 300);
}

/// Compiles `tsx` under Parity and returns its AE1081 findings.
fn scroll_item_size_findings(tsx: &str) -> Vec<AetherDiagnostic> {
    let mut sink = DiagnosticSink::new();
    let result = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("scroll.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    );
    assert!(result.is_ok(), "a warning does not fail the compile:\n{}", sink.to_text());
    sink.diagnostics().iter().filter(|d| d.code == "AE1081").cloned().collect()
}

/// AE1081: `itemHeight` is a fixed row height on a vertical ScrollView, and
/// a row's own `height` -- inline style, a layout attribute, or on a
/// `.map()` template's root -- wins over it. Reported once for the
/// ScrollView, naming those rows; not a row with only a width (the cross
/// axis), no size, a height equal to `itemHeight`, or out of flow.
#[test]
fn test_scroll_item_height_overridden_by_row_height_is_reported() {
    let tsx = r#"
            export default function Demo() {
                const [items, setItems] = useState(["a", "b"]);
                return (
                    <ScrollView id="list" itemHeight={56}>
                        <Box id="tall" style={{ height: 80 }} />
                        <Box id="plain" />
                        <Box id="wide" style={{ width: 200 }} />
                        <Box id="same" style={{ height: 56 }} />
                        <Box id="overlay" style={{ position: "absolute", height: 10 }} />
                        {items.map(item => <Box key={item} id="mapped" height={72} />)}
                    </ScrollView>
                );
            }
        "#;
    let found = scroll_item_size_findings(tsx);
    assert_eq!(found.len(), 1, "{found:#?}");
    let d = &found[0];
    assert_eq!(d.severity, aether_web_ssr::DiagnosticSeverity::Warning);
    assert_eq!(d.title, DiagnosticCode::ScrollItemSizeOverridden.default_title());
    assert!(d.message.contains("'tall'") && d.message.contains("'mapped'"), "{}", d.message);
    for quiet in ["'plain'", "'wide'", "'same'", "'overlay'"] {
        assert!(!d.message.contains(quiet), "{quiet}: {}", d.message);
    }
    assert!(d.message.contains("itemHeight={56}"), "{}", d.message);
    assert!(d.message.contains("vertical") && d.message.contains("height"), "{}", d.message);
    assert!(d.span.snippet.contains("itemHeight={56}"), "{:?}", d.span);
    let fix = d.suggested_fix.as_deref().unwrap_or("");
    assert!(fix.contains("Remove the height") && fix.contains("remove `itemHeight`"), "{fix}");
}

/// AE1081 on a horizontal ScrollView: the row size is a width, so a row's
/// own `width` is reported and its `height` (the cross axis) is not. The
/// axis is `layout_style.direction`, as the layout solver reads it, set by
/// the `direction` prop or an inline `flexDirection`.
#[test]
fn test_scroll_item_height_overridden_by_row_width_on_a_row_scroll() {
    for axis in [r#"direction="horizontal""#, r#"style={{ flexDirection: "row" }}"#] {
        let tsx = format!(
            r#"
            export default function Demo() {{
                return (
                    <ScrollView id="carousel" itemHeight={{120}} {axis}>
                        <Box id="card" style={{{{ width: 200 }}}} />
                        <Box id="tallcard" style={{{{ height: 300 }}}} />
                    </ScrollView>
                );
            }}
        "#
        );
        let found = scroll_item_size_findings(&tsx);
        assert_eq!(found.len(), 1, "{axis}: {found:#?}");
        let message = &found[0].message;
        assert!(message.contains("row 'card' "), "{axis}: {message}");
        assert!(!message.contains("'tallcard'"), "{axis}: {message}");
        assert!(
            message.contains("horizontal") && message.contains("own width"),
            "{axis}: {message}"
        );
    }
}

/// No AE1081 without `itemHeight`, nor when no row sets a main-axis size
/// (a vertical ScrollView whose rows set only widths, or nothing).
#[test]
fn test_scroll_item_height_not_reported_without_a_conflict() {
    let without_item_height = r#"
            export default function Demo() {
                return (
                    <ScrollView id="list">
                        <Box id="tall" style={{ height: 80 }} />
                    </ScrollView>
                );
            }
        "#;
    assert!(scroll_item_size_findings(without_item_height).is_empty());
    let no_main_size = r#"
            export default function Demo() {
                return (
                    <ScrollView id="list" itemHeight={56}>
                        <Box id="wide" style={{ width: 200 }} />
                        <Text>row</Text>
                        <Box id="plain" />
                    </ScrollView>
                );
            }
        "#;
    assert!(scroll_item_size_findings(no_main_size).is_empty());
}

#[test]
fn test_drawer_visibility_and_direction_use_drawer_fields() {
    let tsx = r#"
            export default function Demo() {
                const [menuOpen, setMenuOpen] = useState(false);
                const [dlgOpen, setDlgOpen] = useState(false);
                return (
                    <Box id="root">
                        <Drawer id="menu" visible={menuOpen} direction="right" modal={false}>
                            <Text text="menu" />
                        </Drawer>
                        <Drawer id="sheet" visibleKey="sheetOpen" anchor="bottom">
                            <Text text="sheet" />
                        </Drawer>
                        <Dialog id="dlg" visible={dlgOpen}>
                            <Text text="dlg" />
                        </Dialog>
                    </Box>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();

    let menu = root.children().get(0).unwrap();
    assert_eq!(menu.r#type(), NodeType::Drawer);
    assert_eq!(menu.drawer_visible_key().to_str().unwrap(), "menuOpen");
    assert!(menu.dialog_visible_key().is_empty());
    assert_eq!(menu.drawer_direction().to_str().unwrap(), "right");
    assert!(menu.has_drawer_modal());
    assert!(!menu.drawer_modal());
    assert!(menu.component_props().get("direction").is_none());

    let sheet = root.children().get(1).unwrap();
    assert_eq!(sheet.drawer_visible_key().to_str().unwrap(), "sheetOpen");
    assert_eq!(sheet.drawer_direction().to_str().unwrap(), "bottom");

    // Dialogs are untouched by the Drawer routing.
    let dlg = root.children().get(2).unwrap();
    assert_eq!(dlg.r#type(), NodeType::Dialog);
    assert_eq!(dlg.dialog_visible_key().to_str().unwrap(), "dlgOpen");
    assert!(dlg.drawer_visible_key().is_empty());
}

#[test]
fn test_gesture_strings_and_drag_keys_in_both_scripting_modes() {
    let tsx = r#"
            export default function Demo() {
                const [liked, setLiked] = useState(false);
                const [x, setX] = useState(0);
                const [y, setY] = useState(0);
                return (
                    <Box id="root">
                        <Box id="card"
                            onLongPress={() => setLiked(true)}
                            onDoubleTap={() => Aether.navigate("/detail")}
                            onDrag={(dx, dy) => { setX(dx); setY(dy); }}>
                            <Text text="card" />
                        </Box>
                    </Box>
                );
            }
        "#;
    for scripting in [true, false] {
        let mut sink = aether_web_ssr::DiagnosticSink::new();
        let pb = compile_tsx_with_sink_profile_and_scripting(
            tsx,
            Path::new("gest.tsx"),
            &mut sink,
            CompilerProfile::Parity,
            scripting,
        )
        .unwrap_or_else(|_| {
            panic!(
                "Compilation failed (scripting={}): {:?}",
                scripting,
                sink.diagnostics()
                    .iter()
                    .map(|d| format!("{} {}", d.code, d.message))
                    .collect::<Vec<_>>()
            )
        });
        let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
        let card = screen.root().children().get(0).unwrap();
        assert!(card.has_gesture(), "scripting={}", scripting);
        let g = card.gesture();
        assert!(g.on_long_press().is_empty(), "{g:?}");
        assert!(g.on_double_tap().is_empty(), "{g:?}");
        // `onDrag` no longer replaces the GestureConfig, so the strings
        // written above survive, and the second setter becomes drag_y_key.
        assert_eq!(g.drag_x_key().to_str().unwrap(), "x");
        assert_eq!(g.drag_y_key().to_str().unwrap(), "y");
        // Typed Actions are still emitted alongside.
        let triggers: Vec<String> =
            card.actions().iter().map(|a| a.trigger().to_str().unwrap().to_string()).collect();
        assert!(triggers.contains(&"onLongPress".to_string()));
        assert!(triggers.contains(&"onDoubleTap".to_string()));
    }
}

/// The attribute table is one row per spelling in byte order -- `lookup` is
/// a binary search -- with no spelling twice, and it is case-sensitive: the
/// alias map in `apply_attribute` is where spellings fold.
#[test]
fn attribute_table_is_in_byte_order_without_duplicates() {
    for pair in attr_table::ATTRS.windows(2) {
        assert!(pair[0].0 < pair[1].0, "`{}` must sort before `{}`", pair[0].0, pair[1].0);
    }
    assert!(attr_table::lookup("className").is_some());
    assert!(attr_table::lookup("classname").is_none());
    assert!(attr_table::lookup("").is_none());
}

/// Every spelling the 1,200-line `match` the table replaced (Stage 5.3)
/// handled has a row, and nothing else does. A new row is a new attribute
/// of the primitives -- a `Vocab` or a kind, a fixture, and a line here --
/// and a lost row is an attribute that silently became a component prop.
#[test]
fn table_covers_every_name_the_match_handled() {
    const NAMES: &[&str] = &[
        "a11y-is-container",
        "a11yExpanded",
        "a11yHeadingLevel",
        "a11yHidden",
        "a11yHint",
        "a11yIsContainer",
        "a11yLabel",
        "a11yLive",
        "a11yRole",
        "abbr",
        "accept",
        "action",
        "alt",
        "anchor",
        "animation",
        "aria-busy",
        "aria-checked",
        "aria-controls",
        "aria-current",
        "aria-disabled",
        "aria-invalid",
        "aria-labelledby",
        "aria-modal",
        "aria-pressed",
        "aria-readonly",
        "aria-required",
        "aria-selected",
        "aria-valuemax",
        "aria-valuemin",
        "aria-valuenow",
        "aria-valuetext",
        "ariaBusy",
        "ariaChecked",
        "ariaControls",
        "ariaCurrent",
        "ariaDisabled",
        "ariaInvalid",
        "ariaLabelledBy",
        "ariaModal",
        "ariaPressed",
        "ariaReadOnly",
        "ariaRequired",
        "ariaSelected",
        "ariaValueMax",
        "ariaValueMin",
        "ariaValueNow",
        "ariaValueText",
        "autoCapitalize",
        "autoComplete",
        "autoCorrect",
        "autoDismissMs",
        "autocapitalize",
        "autocorrect",
        "autofocus",
        "autoplay",
        "backdropBlur",
        "blurDataURL",
        "checked",
        "cite",
        "className",
        "cols",
        "colspan",
        "contentEditable",
        "contenteditable",
        "controls",
        "crossorigin",
        "data-logging-payload",
        "data-testid",
        "data-track-desc",
        "data-track-id",
        "data-track-type",
        "data-ve-id",
        "data-ve-type",
        "data-ved",
        "datalistId",
        "dateTime",
        "dialogVisibleKey",
        "dir",
        "direction",
        "disabled",
        "dismissible",
        "download",
        "dragXKey",
        "dragYKey",
        "drag_x_key",
        "drag_y_key",
        "draggable",
        "drawerVisibleKey",
        "edge",
        "encType",
        "endReachedThreshold",
        "enterKeyHint",
        "enterkeyhint",
        "facing",
        "fetchpriority",
        "fill",
        "filled",
        "for",
        "form",
        "formAction",
        "formEncType",
        "formMethod",
        "formNoValidate",
        "formTarget",
        "formenctype",
        "fullResUrl",
        "gallery",
        "headers",
        "height",
        "hidden",
        "high",
        "href",
        "id",
        "inert",
        "infiniteAnimation",
        "inputMode",
        "inputStateKey",
        "inputmode",
        "isLoadingKey",
        "isSelected",
        "itemHeight",
        "label",
        "lang",
        "lazyTargetUrl",
        "list",
        "loading",
        "loggingPayload",
        "loop",
        "low",
        "max",
        "maxlength",
        "method",
        "min",
        "minlength",
        "mirrorInRtl",
        "modal",
        "multiline",
        "multiple",
        "muted",
        "name",
        "noValidate",
        "nodeTitle",
        "object-fit",
        "objectFit",
        "open",
        "optimum",
        "orientation",
        "overscan",
        "pattern",
        "peekFraction",
        "placeholder",
        "placement",
        "playbackRate",
        "playsinline",
        "popover",
        "popoverTarget",
        "popoverTargetAction",
        "popovertarget",
        "popovertargetaction",
        "poster",
        "prefetch",
        "preload",
        "priority",
        "readonly",
        "referrerpolicy",
        "rel",
        "replace",
        "required",
        "reversed",
        "rows",
        "rowspan",
        "sandbox",
        "scope",
        "scrimOpacity",
        "scrollIndicatorVisible",
        "selected",
        "sharedElement",
        "side",
        "size",
        "sizes",
        "spellCheck",
        "spellcheck",
        "src",
        "srcdoc",
        "srcset",
        "start",
        "stateKey",
        "step",
        "stroke",
        "sync-trigger",
        "syncDebounce",
        "syncTrigger",
        "sync_trigger",
        "tabIndex",
        "target",
        "title",
        "to",
        "trackingDescription",
        "trackingId",
        "trackingType",
        "type",
        "url",
        "value",
        "variant",
        "vertical",
        "viewBox",
        "virtualized",
        "visibleKey",
        "visible_key",
        "width",
        "wrap",
        "zoomable",
    ];
    for name in NAMES {
        assert!(attr_table::lookup(name).is_some(), "`{name}` has no row");
    }
    let rows: Vec<&str> = attr_table::ATTRS.iter().map(|(name, _)| *name).collect();
    assert_eq!(rows, NAMES, "the table's rows are exactly the names the match handled");
}

/// The bare forms. A valueless attribute reaches the table as the text
/// "true" and `popover=""` as the empty string; HTML gives both the same
/// meaning, which is never the word "true": a decorative image, a download
/// the server names, an auto popover.
#[test]
fn bare_alt_download_and_popover_take_their_html_meaning() {
    let tsx = r#"
            export default function Demo() {
                return (
                    <Box id="root">
                        <img id="deco" src="/x.png" alt />
                        <a id="dl_bare" href="/report.csv" download>Report</a>
                        <a id="dl_named" href="/report.csv" download="report-2026.csv">Report</a>
                        <div id="pop_empty" popover="">x</div>
                        <div id="pop_bare" popover>x</div>
                        <div id="pop_manual" popover="manual">x</div>
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    let deco = root.children().get(0).unwrap();
    assert_eq!(deco.image_alt().to_str().unwrap(), "");

    let dl_bare = root.children().get(1).unwrap();
    assert!(dl_bare.has_download_filename(), "a bare `download` is presence");
    assert_eq!(dl_bare.download_filename().to_str().unwrap(), "");
    let dl_named = root.children().get(2).unwrap();
    assert_eq!(dl_named.download_filename().to_str().unwrap(), "report-2026.csv");

    assert_eq!(root.children().get(3).unwrap().popover_mode().to_str().unwrap(), "auto");
    assert_eq!(root.children().get(4).unwrap().popover_mode().to_str().unwrap(), "auto");
    assert_eq!(root.children().get(5).unwrap().popover_mode().to_str().unwrap(), "manual");
}

/// The drawer-edge words are a drawer's only: on any other node `side`,
/// `placement`, ... are the component's own props (the untyped policy), as
/// they were when the arm was guarded on the node type.
#[test]
fn drawer_edge_words_are_component_props_off_a_drawer() {
    let tsx = r#"
            export default function Demo() {
                return (
                    <Box id="root">
                        <Drawer id="d" side="end">x</Drawer>
                        <Box id="c" side="left" placement="top" />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    let drawer = root.children().get(0).unwrap();
    assert_eq!(drawer.drawer_direction().to_str().unwrap(), "end");
    assert!(drawer.component_props().get("side").is_none());

    let plain = root.children().get(1).unwrap();
    assert!(plain.drawer_direction().to_str().unwrap().is_empty());
    assert_eq!(
        plain.component_props().get("side").unwrap().string_value().to_str().unwrap(),
        "left"
    );
    assert_eq!(
        plain.component_props().get("placement").unwrap().string_value().to_str().unwrap(),
        "top"
    );
}

/// `direction` on a `Stack` or `ScrollView` is its flex axis:
/// `layout_style.direction`, which the solver, SSR and the mobile renderers
/// read -- not a component prop, which none of them do. It overrides an
/// element-implied axis (`HStack`), an inline `flexDirection` overrides it
/// in either attribute order, and an unrecognized word or any other node
/// keeps the untyped policy.
#[test]
fn direction_on_a_stack_or_scroll_view_is_its_layout_axis() {
    let tsx = r#"
            export default function Demo() {
                return (
                    <Box id="root">
                        <ScrollView id="carousel" direction="horizontal" />
                        <Stack id="row" direction="row-reverse" />
                        <HStack id="flipped" direction="vertical" />
                        <HStack id="implied" />
                        <Stack id="styled_after" direction="horizontal"
                            style={{ flexDirection: "column" }} />
                        <Stack id="styled_before" style={{ flexDirection: "column" }}
                            direction="horizontal" />
                        <Stack id="odd" direction="diagonal" />
                        <Box id="box" direction="horizontal" />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let child = |i: usize| root.children().get(i).unwrap();
    let direction = |i: usize| child(i).layout_style().direction().css().to_string();

    let expected = [
        (0, "horizontal"),
        (1, "horizontal"),
        (2, "vertical"),
        (3, "horizontal"),
        (4, "vertical"),
        (5, "vertical"),
    ];
    for (i, want) in expected {
        assert_eq!(direction(i), want, "child {i}");
        assert!(child(i).component_props().get("direction").is_none(), "child {i}");
    }
    // `row-reverse` is the row axis in reverse order, as `flexDirection` lowers it.
    assert!(child(1).layout_style().flex_reverse());
    assert!(!child(0).layout_style().flex_reverse());
    assert_eq!(child(0).r#type(), NodeType::ScrollView);

    // Not an axis word, or not a flex container: the component's own prop.
    for i in [6, 7] {
        assert!(direction(i).is_empty(), "child {i}");
        assert!(child(i).component_props().get("direction").is_some(), "child {i}");
    }
}

/// A class list is text, so a template literal and a `+` are the list
/// written in pieces. Round 3: both used to fall through to the general
/// value path, which reads neither, and became a `className` state binding
/// that no renderer reads -- the classes reached no platform at all.
#[test]
fn test_a_static_class_list_is_read_through_templates_and_concatenation() {
    let tsx = r#"
            const BASE = "card";
            const SIZE = 2;
            export default function Demo() {
                return (
                    <Box id="root">
                        <Box id="tpl" className={`${BASE} p-${SIZE}`} />
                        <Box id="cat" className={"a " + BASE} />
                        <Box id="ident" className={BASE} />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    // A node with two or more classes also carries a generated `_c_<hash>`
    // for each pair of them, which is the compound-selector machinery and
    // not part of what was written.
    let classes = |i: usize| -> Vec<String> {
        root.children()
            .get(i)
            .unwrap()
            .class_selectors()
            .iter()
            .map(|s| s.to_str().unwrap().to_string())
            .filter(|c| !c.starts_with("_c_"))
            .collect()
    };

    // The hole is not separated from `p-`, so it is one class, not two.
    assert_eq!(classes(0), vec!["card".to_string(), "p-2".to_string()]);
    assert_eq!(classes(1), vec!["a".to_string(), "card".to_string()]);
    assert_eq!(classes(2), vec!["card".to_string()]);
}

/// `+` joins in class position and nowhere else: the same expression on a
/// numeric attribute is still addition, which is why the reading lives in
/// `class_names.rs` rather than in `extract_static_expr_value`.
#[test]
fn test_addition_stays_addition_outside_a_class_list() {
    let tsx = r#"
            export default function Demo() {
                return <Box id="root"><Input id="i" maxlength={1 + 2} /></Box>;
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let input = screen.root().children().get(0).unwrap();
    // `12` is what the class-position reading would give, joining the two
    // operands as text. It is 0 rather than 3 because the general value path
    // does not fold arithmetic either, which is how it already was.
    assert_ne!(input.max_length(), 12);
}

/// React puts no class on the element for `null`, `undefined` or `false`,
/// which is what the guard shapes resolve to. `className={false}` used to
/// name a class `false`.
#[test]
fn test_a_falsy_class_list_names_no_class() {
    let tsx = r#"
            export default function Demo() {
                return (
                    <Box id="root">
                        <Box id="a" className={false} />
                        <Box id="b" className={null} />
                        <Box id="c" className={undefined} />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    for i in 0..3 {
        let child = root.children().get(i).unwrap();
        assert_eq!(child.class_selectors().len(), 0, "child {i} carries a class");
    }
}

/// A class list that reads state is carried as `class_expr`, one CEL
/// expression the clients add to `class_selectors`. It used to become a
/// `className` state binding, which reached the mobile clients -- the core
/// merges that key into the class list -- but neither the HTML nor the
/// hydration registry, so the class was mobile-only and nothing was said.
#[test]
fn test_a_state_dependent_class_list_becomes_a_class_expression() {
    let tsx = r#"
            export default function App() {
                const [active, setActive] = useState(false);
                return (
                    <Box id="root">
                        <Text id="t" className={active ? "row row-active" : "row"}>Ada</Text>
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let text = screen.root().children().get(0).unwrap();
    assert!(text.has_class_expr(), "no class expression was carried");
    // Nothing in this list folds, so there is no static selector to keep;
    // the expression carries the whole of it.
    assert_eq!(
        text.class_selectors().len(),
        0,
        "a wholly dynamic list left a static selector behind"
    );
    // The `className` binding is gone. It is `class_expr` that the core now
    // reads, and the two must not both be live: the binding *replaces* a
    // node's class list where the expression only adds to it.
    assert!(
        !text
            .state_bindings()
            .iter()
            .any(|b| aether_style_kv::effective_binding_key(b) == "className"),
        "a className state binding survived"
    );
}

/// Carrying the expression is not a finding. Every client reads the field:
/// the web runtime evaluates it, and the shared core folds it into
/// `class_selectors` before Android or iOS sees the node. This asserts the
/// silence, because the reverse -- warning that a supported thing is
/// unsupported -- is what the previous `AE1078` did.
#[test]
fn test_a_carried_class_expression_is_not_a_finding() {
    let tsx = r#"
            export default function App() {
                const [active, setActive] = useState(false);
                return (
                    <Box id="root">
                        <Text id="t" className={active ? "row row-active" : "row"}>Ada</Text>
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    assert!(compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("row.tsx"),
        &mut sink,
        CompilerProfile::Parity
    )
    .is_ok());
    // Not the "nowhere to go" finding either: the class is carried, it is
    // simply not known here.
    assert!(
        !sink.diagnostics().iter().any(|d| d.code == "AE1077" || d.code == "AE1078"),
        "{:#?}",
        sink.diagnostics()
    );
}

/// `styles.card` in class position is a `StyleSheet.create` entry -- a set
/// of style properties, with no class name to be had from it. The finding
/// names the fix (`style={styles.card}`) rather than talking about state,
/// which has nothing to do with the mistake.
#[test]
fn test_a_stylesheet_entry_in_class_position_names_the_style_attribute() {
    let tsx = r#"
            const styles = StyleSheet.create({ card: { padding: 8 } });
            export default function Demo() {
                return <Box id="root"><Box id="c" className={styles.card} /></Box>;
            }
        "#;
    let mut sink = DiagnosticSink::new();
    assert!(compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("card.tsx"),
        &mut sink,
        CompilerProfile::Parity
    )
    .is_ok());
    let found: Vec<&AetherDiagnostic> =
        sink.diagnostics().iter().filter(|d| d.code == "AE1077").collect();
    assert_eq!(found.len(), 1, "{:#?}", sink.diagnostics());
    let fix = found[0].suggested_fix.as_deref().unwrap_or("");
    assert!(fix.contains("style={styles.card}"), "{fix}");
}

#[test]
fn test_form_enc_type_lowering_and_propagation() {
    use layout_rust_proto::{CommandType, FormEncType};

    let tsx = r#"
        export default function CheckoutForm() {
            return (
                <form
                    id="checkout"
                    encType="urlencoded"
                    onSubmit={() => serverAction("/api/checkout", { a: "1" })}
                >
                    <button
                        id="btn_inherit"
                        type="submit"
                        onClick={() => serverAction("/api/checkout")}
                    >
                        Pay Form
                    </button>
                    <button
                        id="btn_override"
                        type="submit"
                        formEncType="json"
                        onClick={() => serverAction("/api/checkout/json")}
                    >
                        Pay JSON
                    </button>
                </form>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let form = screen.root();
    assert_eq!(form.form_enc_type(), FormEncType::UrlEncoded);
    let submit_action = form.actions().get(0).expect("form onSubmit action");
    let submit_cmd = submit_action.commands().get(0).expect("form onSubmit command");
    assert_eq!(submit_cmd.r#type(), CommandType::ServerAction);
    assert_eq!(submit_cmd.server_action_params().enc_type(), FormEncType::UrlEncoded);

    let btn_inherit = form.children().get(0).expect("btn_inherit");
    let inherit_cmd = btn_inherit
        .actions()
        .get(0)
        .expect("btn_inherit action")
        .commands()
        .get(0)
        .expect("btn_inherit command");
    assert_eq!(inherit_cmd.server_action_params().enc_type(), FormEncType::UrlEncoded);

    let btn_override = form.children().get(1).expect("btn_override");
    assert_eq!(btn_override.form_enc_type(), FormEncType::Json);
    let override_cmd = btn_override
        .actions()
        .get(0)
        .expect("btn_override action")
        .commands()
        .get(0)
        .expect("btn_override command");
    assert_eq!(override_cmd.server_action_params().enc_type(), FormEncType::Json);
}

#[test]
fn test_dynamic_url_aliases_emit_single_canonical_url_binding() {
    let tsx = r#"
            export default function Demo() {
                const [imgUrl] = useState("/a.png");
                const [linkUrl] = useState("/home");
                return (
                    <Box id="root">
                        <Image id="img" src={imgUrl} />
                        <Link id="lnk" href={linkUrl}>Go</Link>
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    let img = root.children().get(0).unwrap();
    let img_keys: Vec<&str> =
        img.state_bindings().iter().map(|b| aether_style_kv::effective_binding_key(b)).collect();
    assert_eq!(img_keys, vec!["url"]);

    let lnk = root.children().get(1).unwrap();
    let lnk_keys: Vec<&str> =
        lnk.state_bindings().iter().map(|b| aether_style_kv::effective_binding_key(b)).collect();
    assert_eq!(lnk_keys, vec!["url"]);
}

#[test]
fn test_screen_language_and_direction_pinning() {
    let tsx_root = r#"
        export default function ArabicDemo() {
            return (
                <Screen lang="ar" dir="rtl">
                    <Text>مرحبا</Text>
                </Screen>
            );
        }
    "#;
    let pb_root = compile_str(tsx_root).expect("Compilation failed");
    let screen_root = UIScreen::parse(&pb_root).expect("Protobuf parse failed");
    assert_eq!(screen_root.language_tag().to_str().unwrap(), "ar");
    assert_eq!(screen_root.layout_direction(), layout_rust_proto::LayoutDirection::Rtl);

    let tsx_legacy = r#"
        export default function HebrewDemo() {
            return (
                <div lang="iw">
                    <Text>שלום</Text>
                </div>
            );
        }
    "#;
    let pb_legacy = compile_str(tsx_legacy).expect("Compilation failed");
    let screen_legacy = UIScreen::parse(&pb_legacy).expect("Protobuf parse failed");
    assert_eq!(screen_legacy.language_tag().to_str().unwrap(), "he");
    assert_eq!(screen_legacy.layout_direction(), layout_rust_proto::LayoutDirection::Unspecified);
    assert_eq!(screen_legacy.root().language_tag().to_str().unwrap(), "he");

    let tsx_metadata = r#"
        export const metadata = {
            lang: "ar_EG",
            dir: "ltr",
        };
        export default function MetadataDemo() {
            return (
                <Box>
                    <Text>Egypt LTR override</Text>
                </Box>
            );
        }
    "#;
    let pb_meta = compile_str(tsx_metadata).expect("Compilation failed");
    let screen_meta = UIScreen::parse(&pb_meta).expect("Protobuf parse failed");
    assert_eq!(screen_meta.language_tag().to_str().unwrap(), "ar-EG");
    assert_eq!(screen_meta.layout_direction(), layout_rust_proto::LayoutDirection::Ltr);

    let tsx_invalid = r#"
        export default function InvalidLangDemo() {
            return (
                <div lang="not a tag!!!">
                    <Text>Fallback</Text>
                </div>
            );
        }
    "#;
    let pb_invalid = compile_str(tsx_invalid).expect("Compilation failed");
    let screen_invalid = UIScreen::parse(&pb_invalid).expect("Protobuf parse failed");
    assert_eq!(screen_invalid.language_tag().to_str().unwrap(), "");
}

#[test]
fn test_m25_logical_and_physical_styles_tailwind_classes_dir_auto_and_mirror_in_rtl() {
    let tsx = r##"
        export default function RtlM25Demo() {
            return (
                <Box id="root" dir="auto">
                    <Box
                        id="inline_logical"
                        style={{
                            paddingInlineStart: 12,
                            paddingEnd: 20,
                            marginStart: 8,
                            marginInlineEnd: 16,
                            insetInlineStart: 10,
                            positionEnd: 14,
                            borderInlineStart: "3px solid #112233",
                            borderEndWidth: 2,
                            borderEndColor: "#445566",
                            borderEndStyle: "dashed",
                            borderStartStartRadius: 6,
                            borderStartEndRadius: 8,
                            borderEndStartRadius: 10,
                            borderEndEndRadius: 12,
                            textAlign: "start",
                        }}
                    />
                    <Box
                        id="tw_logical"
                        className="ps-4 pe-2 ms-3 me-1 start-2 end-4 border-s-2 border-s-[#112233] border-e rounded-s-lg rounded-ee-md text-start"
                    />
                    <Box
                        id="tw_physical"
                        className="pl-5 pr-1 ml-2 mr-3 left-1 right-2 border-l-4 rounded-tl-sm rounded-r-xl text-right"
                    />
                    <Image
                        id="mirrored_icon"
                        src="/icons/arrow-forward.svg"
                        className="rtl:-scale-x-100"
                    />
                    <Box
                        id="style_before_class"
                        style={{ paddingInlineStart: 24, textAlign: "end" }}
                        className="ps-4 text-start"
                    />
                </Box>
            );
        }
    "##;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(
        screen.layout_direction(),
        layout_rust_proto::LayoutDirection::Unspecified,
        "dir=auto on root must not pin UIScreen.layout_direction"
    );
    let root = screen.root();
    assert_eq!(root.layout_style().layout_direction(), layout_rust_proto::LayoutDirection::Auto);
    assert!(
        !root.html_passthrough().contains_key("dir"),
        "dir must not leak into html_passthrough"
    );

    let inline_logical = root.children().get(0).unwrap();
    let ls = inline_logical.layout_style();
    assert_eq!(ls.padding().start().dp(), 12.0);
    assert_eq!(ls.padding().end().dp(), 20.0);
    assert_eq!(ls.margin().start().dp(), 8.0);
    assert_eq!(ls.margin().end().dp(), 16.0);
    assert_eq!(ls.inset().start().dp(), 10.0);
    assert_eq!(ls.inset().end().dp(), 14.0);
    assert_eq!(ls.border_sides().start().width_dim().dp(), 3.0);
    assert_eq!(ls.border_sides().start().color().argb(), 0xFF112233);
    assert_eq!(ls.border_sides().end().width_dim().dp(), 2.0);
    assert_eq!(ls.border_sides().end().color().argb(), 0xFF445566);
    assert_eq!(ls.border_sides().end().style(), layout_rust_proto::BorderStyle::Dashed);
    assert_eq!(ls.radius().top_start().dp(), 6.0);
    assert_eq!(ls.radius().top_end().dp(), 8.0);
    assert_eq!(ls.radius().bottom_start().dp(), 10.0);
    assert_eq!(ls.radius().bottom_end().dp(), 12.0);
    assert_eq!(ls.text_style().text_align().css(), "start");

    let tw_logical = root.children().get(1).unwrap();
    let tw_ls = tw_logical.layout_style();
    assert_eq!(tw_ls.padding().start().dp(), 16.0);
    assert_eq!(tw_ls.padding().end().dp(), 8.0);
    assert_eq!(tw_ls.margin().start().dp(), 12.0);
    assert_eq!(tw_ls.margin().end().dp(), 4.0);
    assert_eq!(tw_ls.inset().start().dp(), 8.0);
    assert_eq!(tw_ls.inset().end().dp(), 16.0);
    assert_eq!(tw_ls.border_sides().start().width_dim().dp(), 2.0);
    assert_eq!(tw_ls.border_sides().start().color().argb(), 0xFF112233);
    assert_eq!(tw_ls.border_sides().end().width_dim().dp(), 1.0);
    assert_eq!(tw_ls.radius().top_start().dp(), 8.0);
    assert_eq!(tw_ls.radius().bottom_start().dp(), 8.0);
    assert_eq!(tw_ls.radius().bottom_end().dp(), 6.0);
    assert_eq!(tw_ls.text_style().text_align().css(), "start");

    let tw_phys = root.children().get(2).unwrap();
    let phys_ls = tw_phys.layout_style();
    assert_eq!(phys_ls.padding().left().dp(), 20.0);
    assert_eq!(phys_ls.padding().right().dp(), 4.0);
    assert_eq!(phys_ls.margin().left().dp(), 8.0);
    assert_eq!(phys_ls.margin().right().dp(), 12.0);
    assert_eq!(phys_ls.inset().left().dp(), 4.0);
    assert_eq!(phys_ls.inset().right().dp(), 8.0);
    assert_eq!(phys_ls.border_sides().left().width_dim().dp(), 4.0);
    assert_eq!(phys_ls.radius().top_left().dp(), 2.0);
    assert_eq!(phys_ls.radius().top_right().dp(), 12.0);
    assert_eq!(phys_ls.radius().bottom_right().dp(), 12.0);
    assert_eq!(phys_ls.text_style().text_align().css(), "right");

    let icon = root.children().get(3).unwrap();
    assert!(icon.mirror_in_rtl());

    let style_wins = root.children().get(4).unwrap();
    assert_eq!(style_wins.layout_style().padding().start().dp(), 24.0);
    assert_eq!(style_wins.layout_style().text_style().text_align().css(), "end");
}

/// AE1080: content distribution on a Box has nothing to distribute (its one
/// grid track fills it); the finding points at item alignment. A Stack is
/// not reported, nor is `.ae-center`, which also sets item alignment, nor a
/// Box that is a flex container (`.ae-block` semantic tag, `display: flex`).
#[test]
fn test_content_distribution_on_a_box_is_reported() {
    let tsx = r#"
            export default function Demo() {
                return (
                    <Stack id="root" style={{ justifyContent: "center" }}>
                        <Box id="b" style={{ justifyContent: "center", alignContent: "end" }} />
                        <Box id="c" className="ae-center" style={{ justifyContent: "center" }} />
                        <Box id="d" style={{ justifyItems: "center", alignItems: "center" }} />
                        <section id="e" style={{ justifyContent: "center" }} />
                        <Box id="f" style={{ display: "flex", justifyContent: "center" }} />
                        <ZStack id="g" style={{ alignItems: "center", justifyContent: "center" }} />
                        <Text id="t2" value="world" />
                    </Stack>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("box.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    )
    .expect("compile");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let by_id = |id: &str| {
        root.children()
            .iter()
            .find(|c| c.id().to_str().unwrap() == id)
            .unwrap_or_else(|| panic!("no node {id}"))
    };
    let g = by_id("g");
    assert_eq!(g.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(g.layout_style().align_items(), layout_rust_proto::CssAlign::Center);
    assert_eq!(g.layout_style().justify_items(), layout_rust_proto::CssAlign::Center);
    assert!(g.layout_style().justify_content().is_unset());
    assert_eq!(by_id("t2").text_value().to_str().unwrap(), "world");
    let found: Vec<&AetherDiagnostic> =
        sink.diagnostics().iter().filter(|d| d.code == "AE1080").collect();
    assert_eq!(found.len(), 1, "{:#?}", sink.diagnostics());
    assert!(
        found[0].message.contains("`justifyContent` and `alignContent`"),
        "{}",
        found[0].message
    );
    let fix = found[0].suggested_fix.as_deref().unwrap_or("");
    assert!(fix.contains("justifyItems") && fix.contains("alignItems"), "{fix}");
}

/// A native view whose package has a manifest takes its declared props typed
/// (native_views/README.md §2): `loop="true"` is a boolean, a number a number,
/// an enum word is checked, and a name the manifest doesn't declare is warned.
#[test]
fn test_native_view_props_are_typed_by_the_package_manifest() {
    aether_web_ssr::native_views::register_native_view_template(
        "SchemaTestView",
        "<x-schema-test></x-schema-test>",
        None,
        None,
    );
    aether_web_ssr::native_views::register_native_view_schema(
        "SchemaTestView",
        &serde_json::json!({
            "name": "@acme/schema-test",
            "props": {
                "src": {"type": "string"},
                "loop": {"type": "boolean"},
                "playbackSpeed": {"type": "number"},
                "repeat": {"type": "integer"},
                "playbackState": {"type": "enum", "values": ["playing", "paused", "stopped"]},
            },
        }),
    );
    let tsx = r#"
            import { SchemaTestView } from '@acme/schema-test';
            export default function Demo() {
                return (
                    <SchemaTestView id="nv" src="/a.json" loop playbackSpeed="1.5" repeat={3}
                        playbackState="playing" tint="red" />
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb_bytes = compile_tsx_with_sink(tsx, Path::new("native_view_props.tsx"), &mut sink)
        .unwrap_or_else(|e| panic!("{e:?}\n{}", sink.to_text()));
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let nv = if root.r#type() == layout_rust_proto::NodeType::NativeView {
        root
    } else {
        root.children().get(0).unwrap()
    };
    assert_eq!(nv.r#type(), layout_rust_proto::NodeType::NativeView);
    let props = nv.component_props();
    assert_eq!(props.get("src").unwrap().string_value().to_str().unwrap(), "/a.json");
    assert!(props.get("loop").unwrap().has_bool_value());
    assert!(props.get("loop").unwrap().bool_value());
    assert_eq!(props.get("playbackSpeed").unwrap().double_value(), 1.5);
    assert_eq!(props.get("repeat").unwrap().int_value(), 3);
    assert_eq!(props.get("playbackState").unwrap().string_value().to_str().unwrap(), "playing");
    let warning = sink
        .diagnostics()
        .iter()
        .find(|d| d.code == "AE1049" && d.message.contains("`tint`"))
        .unwrap_or_else(|| panic!("{}", sink.to_text()));
    assert!(warning.message.contains("@acme/schema-test"), "{}", warning.message);

    let mut bad_sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink_and_profile(
        r#"
            import { SchemaTestView } from '@acme/schema-test';
            export default function Demo() {
                return <SchemaTestView id="nv" playbackState="spinning" playbackSpeed="fast" />;
            }
        "#,
        Path::new("native_view_bad_props.tsx"),
        &mut bad_sink,
        CompilerProfile::Permissive,
    );
    let ae1066: Vec<String> = bad_sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1066")
        .map(|d| d.message.clone())
        .collect();
    assert_eq!(ae1066.len(), 2, "{}", bad_sink.to_text());
    assert!(ae1066[0].contains("playing, paused, stopped"), "{ae1066:?}");
    assert!(ae1066[1].contains("numbers"), "{ae1066:?}");
}

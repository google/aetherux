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

//! Style lowering: `style` objects, stylesheet entries and their order, shorthands, conditional
//! operands, the untyped-key and unsupported-operand findings.
//!
//! Split out of `lower/tests.rs` (Stage 2.2); a child of that module, so
//! `use super::*` sees the compiler's private items and the shared helpers.
#![cfg(test)]

use super::*;
use aether_style_kv::CssKeyword;

#[test]
fn test_box_shadow_and_elevation_compilation() {
    let tsx = r#"
            export default function ShadowDemo() {
                return (
                    <Box style={{ boxShadow: 'var(--shadow-2)' }}>
                        <Box style={{ boxShadow: '0 4px 6px -1px rgba(0, 0, 0, 0.1)' }}>
                            <Box style={{ elevation: 3 }}>
                                <Text>Elevation Demo</Text>
                            </Box>
                        </Box>
                    </Box>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert!(root.has_layout_style());
    assert_eq!(root.layout_style().box_shadows().len(), 1);
    assert_eq!(
        root.layout_style().box_shadows().get(0).unwrap().color().token_key().to_str().unwrap(),
        "shadow-2"
    );

    let child1 = root.children().get(0).unwrap();
    assert!(child1.has_layout_style());
    assert_eq!(child1.layout_style().box_shadows().len(), 1);

    let child2 = child1.children().get(0).unwrap();
    assert!(child2.has_layout_style());
    assert_eq!(child2.layout_style().box_shadows().len(), 1);
    assert_eq!(
        child2.layout_style().box_shadows().get(0).unwrap().color().token_key().to_str().unwrap(),
        "shadow-3"
    );
}

#[test]
fn style_props_land_in_layout_style_not_in_attribute_maps() {
    let tsx = r##"
            export default function StyleDemo() {
                return (
                    <Box
                        id="container"
                        style={{
                            padding: 16,
                            paddingTop: 20,
                            backgroundColor: "#ff0000",
                            flexDirection: "row",
                            alignItems: "center",
                            justifyContent: "space-between",
                            borderRadius: 8,
                            fontSize: 14,
                        }}
                    >
                        {/* A style prop is the same entry in `style`, static as bound. */}
                        <Box padding="30px" backgroundColor="#00ff00" id="direct-props-box">
                            <Text>Hello</Text>
                        </Box>
                    </Box>
                );
            }
        "##;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    // 1. Root element with style={{ ... }}
    assert_eq!(root.id().to_str().unwrap(), "container");
    assert!(root.has_layout_style());
    let style = root.layout_style();
    assert_eq!(style.direction().css(), "horizontal");
    assert_eq!(style.justify_content().css(), "space-between");
    assert_eq!(style.align_items().css(), "center");
    assert_eq!(style.padding().top().dp(), 20.0);
    assert_eq!(style.padding().left().dp(), 16.0);
    assert_eq!(style.padding().right().dp(), 16.0);
    assert_eq!(style.padding().bottom().dp(), 16.0);
    assert_eq!(style.radius().top_left().dp(), 8.0);
    assert_eq!(style.background_color().argb(), 0xFFFF0000);

    // 2. Child element with direct style props
    let child = root.children().get(0).unwrap();
    assert_eq!(child.id().to_str().unwrap(), "direct-props-box");
    assert_eq!(child.layout_style().padding().top().dp(), 30.0);
    assert_eq!(child.layout_style().padding().left().dp(), 30.0);
    assert_eq!(child.layout_style().background_color().argb(), 0xFF00FF00);
    assert!(child.component_props().is_empty());
}

/// A `StyleSheet.create` block is applied in author order, so overlapping
/// keys resolve the way CSS would: the later declaration wins. Before the
/// entries were kept in a `HashMap`, `padding` vs `paddingTop` resolved in
/// whichever order the hash happened to iterate -- and could differ from
/// one compile to the next.
#[test]
fn test_stylesheet_entries_apply_in_author_order_last_wins() {
    fn compile_padding_top(block: &str) -> f32 {
        let tsx = format!(
            r##"
                const styles = StyleSheet.create({{ box: {{ {block} }} }});
                export default function Demo() {{
                    return <Box id="root" style={{styles.box}} />;
                }}
                "##
        );
        let pb_bytes = compile_str(&tsx).expect("Compilation failed");
        let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
        screen.root().layout_style().padding().top().dp()
    }

    for _ in 0..20 {
        // `paddingTop` declared after the shorthand overrides it...
        assert_eq!(compile_padding_top("padding: 8, paddingTop: 0"), 0.0);
        // ...and the shorthand declared after the longhand overrides that.
        assert_eq!(compile_padding_top("paddingTop: 0, padding: 8"), 8.0);
        // A repeated key takes its last value...
        assert_eq!(compile_padding_top("paddingTop: 0, paddingTop: 4"), 4.0);
        assert_eq!(compile_padding_top("padding: 8, paddingTop: 0, paddingTop: 4"), 4.0);
        // ...but keeps its *first* position, exactly as a JavaScript object
        // literal evaluates: `{paddingTop: 0, padding: 8, paddingTop: 4}` is
        // `{paddingTop: 4, padding: 8}`, so the shorthand still lands last.
        assert_eq!(compile_padding_top("paddingTop: 0, padding: 8, paddingTop: 4"), 8.0);
    }
}

/// AE1048 is the census signal for the "native never reads custom_styles"
/// policy: any style key that falls through `apply_style_kv` must be
/// reported, except keys that are web-only by design (those are AE1024's
/// job). It also pins the arms that used to fall through even though the
/// proto already had a typed field for them.
#[test]
fn test_untyped_style_key_diagnostic_and_newly_typed_arms() {
    use aether_web_ssr::DiagnosticSeverity;
    let tsx = r##"
            const styles = StyleSheet.create({
                sheet: { zIndex: 5, maxLines: 3 },
            });
            export default function UntypedDemo() {
                return (
                    <Box
                        id="root"
                        style={{
                            flexBasis: "50%",
                            gridAutoFlow: "dense",
                            float: "left",
                            position: "absolute",
                            top: 10,
                            left: 20,
                            cursor: "pointer",
                            width: 100,
                            lineClamp: 2,
                            fontFamily: "Roboto",
                            borderTopLeftRadius: 4,
                            borderBottomRightRadius: 6,
                            outline: "2px dashed #00ff00",
                            outlineOffset: 3,
                            hoverStyle: { transform: "scale(1.1)" },
                        }}
                    >
                        <Text id="t" style={styles.sheet}>Hi</Text>
                        <Image id="img" src="foo.png" style={{ objectFit: "cover" }} />
                    </Box>
                );
            }
        "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb_bytes =
        compile_tsx_with_sink(tsx, Path::new("untyped.tsx"), &mut sink).expect("compile");

    let ae1048: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1048").collect();
    // Reported: inline `gridAutoFlow`.
    assert!(
        ae1048
            .iter()
            .any(|d| d.severity == DiagnosticSeverity::Warning
                && d.message.contains("'gridAutoFlow'"))
    );
    // Not reported: typed keys (`zIndex`, `position`, `top`, `left`, `transform`, `objectFit`,
    // `flexBasis`, etc.), and web-only-by-design keys (AE1024 owns those).
    for typed in [
        "'zIndex'",
        "'width'",
        "'flexBasis'",
        "'lineClamp'",
        "'fontFamily'",
        "'outline'",
        "'outlineOffset'",
        "'maxLines'",
        "'borderTopLeftRadius'",
        "'position'",
        "'top'",
        "'left'",
        "'transform'",
        "'objectFit'",
    ] {
        assert!(!ae1048.iter().any(|d| d.message.contains(typed)), "unexpected AE1048 for {typed}");
    }
    assert!(!ae1048.iter().any(|d| d.message.contains("'cursor'")));
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1024" && d.message.contains("float")));
    // Every AE1048 carries a real source span so Studio can underline it.
    assert!(ae1048.iter().all(|d| d.span.length > 0));

    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let ls = root.layout_style();
    assert_eq!(ls.position(), layout_rust_proto::PositionType::Absolute);
    assert_eq!(ls.inset().top().dp(), 10.0);
    assert_eq!(ls.inset().left().dp(), 20.0);
    assert_eq!(ls.flex_basis().percentage(), 0.5);
    assert_eq!(root.hover_style().layout_style().transform().scale_x(), 1.1);
    assert_eq!(ls.text_style().max_lines(), 2);
    assert_eq!(ls.text_style().font_family().to_str().unwrap(), "Roboto");
    assert_eq!(ls.radius().top_left().dp(), 4.0);
    assert_eq!(ls.radius().bottom_right().dp(), 6.0);
    assert!(!ls.radius().has_top_right());
    assert!(ls.has_outline());
    assert_eq!(ls.outline().width().dp(), 2.0);
    assert_eq!(ls.outline().style(), layout_rust_proto::BorderStyle::Dashed);
    assert_eq!(ls.outline().color().argb(), 0xFF00FF00);
    assert_eq!(ls.outline().offset().dp(), 3.0);
    // Only the genuinely untyped keys remain in css_passthrough.
    assert!(ls.css_passthrough().contains_key("grid-auto-flow"));
    assert!(!ls.css_passthrough().contains_key("flex-basis"), "flex-basis is typed");
    assert!(!ls.css_passthrough().contains_key("position"), "position is typed");
    assert!(!ls.css_passthrough().contains_key("cursor"), "cursor is typed");
    assert!(!ls.css_passthrough().contains_key("line-clamp"));
    assert!(!ls.css_passthrough().contains_key("outline"));
    assert!(!ls.css_passthrough().contains_key("font-family"));

    let text = root.children().get(0).unwrap();
    assert_eq!(text.layout_style().text_style().max_lines(), 3);
    assert_eq!(text.layout_style().z_index(), 5);

    let img = root.children().get(1).unwrap();
    assert_eq!(img.image_aspect_scale().to_str().unwrap(), "cover");
}

fn padding_of(style: &str) -> (f32, f32, f32, f32) {
    let screen = compile_root(&format!("<Box style={{{{{style}}}}} />"));
    let p = screen.root().layout_style().padding();
    (p.top().dp(), p.right().dp(), p.bottom().dp(), p.left().dp())
}

#[test]
fn test_padding_axis_shorthands_merge_per_axis() {
    // The other axis is left alone, not zeroed.
    assert_eq!(padding_of("paddingVertical: 4"), (4.0, 0.0, 4.0, 0.0));
    assert_eq!(padding_of("paddingHorizontal: 12, paddingVertical: 4"), (4.0, 12.0, 4.0, 12.0));
    assert_eq!(
        padding_of("padding: 8, paddingVertical: 4"),
        (4.0, 8.0, 4.0, 8.0),
        "was (4, 0, 4, 0)"
    );
    assert_eq!(padding_of("padding: 8, paddingHorizontal: 2"), (8.0, 2.0, 8.0, 2.0));
    // Author order decides, like every other entry.
    assert_eq!(padding_of("paddingVertical: 4, padding: 8"), (8.0, 8.0, 8.0, 8.0));
    assert_eq!(padding_of("paddingVertical: 4, paddingTop: 1"), (1.0, 0.0, 4.0, 0.0));
    let screen = compile_root("<Box style={{marginHorizontal: 6, marginVertical: 3}} />");
    let m = screen.root().layout_style().margin();
    assert_eq!(
        (m.top().dp(), m.right().dp(), m.bottom().dp(), m.left().dp()),
        (3.0, 6.0, 3.0, 6.0)
    );
}

/// The keys of `node`'s bound style properties: each `StyleOverride`'s field
/// key, then the string keys of its other bindings.
fn style_binding_keys(node: &layout_rust_proto::UINodeView<'_>) -> Vec<String> {
    node.style_overrides()
        .iter()
        .map(|o| aether_style_kv::style_field_spec(o.field()).unwrap().key.to_string())
        .chain(
            node.state_bindings()
                .iter()
                .map(|b| aether_style_kv::effective_binding_key(b).to_string()),
        )
        .collect()
}

#[test]
fn test_conditional_style_operands_bind_per_property() {
    let tsx = r##"
            const styles = StyleSheet.create({
                base: { fontSize: 16, color: '#111' },
                done: { fontSize: 16, color: '#999', textDecorationLine: 'line-through' },
            });
            function Chip({ dark }) {
                return <Box id="chip" style={dark ? styles.done : styles.base} />;
            }
            export default function App() {
                const [done, setDone] = useState(false);
                return (
                    <Box id="root">
                        <Text id="t1" style={done ? styles.done : styles.base}>a</Text>
                        <Text id="t2" style={[styles.base, done && styles.done]}>b</Text>
                        <Text id="t3" style={[styles.base, done && { color: 'red' }, { color: 'blue' }]}>c</Text>
                        <Text id="t4" style={[{ color: done ? 'red' : 'blue' }, done && { color: 'green' }]}>d</Text>
                        <Chip dark={true} />
                        <Text id="t5" style={[styles.base, null, false, undefined, 0, '']}>e</Text>
                    </Box>
                );
            }
        "##;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let by_id = |id: &str| {
        root.children()
            .iter()
            .find(|c| c.id().to_str().unwrap() == id)
            .unwrap_or_else(|| panic!("no node {id}"))
    };

    // A ternary between two sheet entries: the property they agree on
    // is static, the others are `done ? a : b` bindings (`""` = unset).
    let t1 = by_id("t1");
    assert_eq!(t1.layout_style().text_style().font_size().dp(), 16.0);
    assert_eq!(style_binding_keys(&t1), vec!["color", "textDecoration"]);
    let color = binding_atoms(&t1, "color");
    assert_eq!(color[0], "fn:_?_:_");
    assert!(color[1].starts_with("id:"), "{color:?}");
    assert_eq!(&color[2..], ["str:#999", "str:#111"]);
    let deco = binding_atoms(&t1, "textDecoration");
    assert_eq!(&deco[2..], ["str:line-through", "str:"]);

    // `[base, done && done_style]`: the false branch is what `base` set.
    let t2 = by_id("t2");
    assert_eq!(t2.layout_style().text_style().font_size().dp(), 16.0);
    assert_eq!(style_binding_keys(&t2), vec!["color", "textDecoration"]);
    assert_eq!(&binding_atoms(&t2, "color")[2..], ["str:#999", "str:#111"]);
    assert_eq!(&binding_atoms(&t2, "textDecoration")[2..], ["str:line-through", "str:"]);

    // A later static entry wins over an earlier conditional one.
    let t3 = by_id("t3");
    assert!(style_binding_keys(&t3).is_empty(), "{:?}", style_binding_keys(&t3));
    assert!(t3.layout_style().text_style().has_color());

    // A conditional entry over an earlier dynamic one nests it:
    // `done ? 'green' : (done ? 'red' : 'blue')`.
    let t4 = by_id("t4");
    assert_eq!(style_binding_keys(&t4), vec!["color"]);
    let atoms = binding_atoms(&t4, "color");
    assert_eq!(atoms.iter().filter(|a| *a == "fn:_?_:_").count(), 2, "{atoms:?}");
    assert_eq!(atoms[2], "str:green", "{atoms:?}");
    assert_eq!(&atoms[atoms.len() - 2..], ["str:red", "str:blue"], "{atoms:?}");

    // A test decided at compile time picks a branch: no bindings.
    let chip = by_id("chip");
    assert!(style_binding_keys(&chip).is_empty());
    assert_eq!(
        chip.layout_style().text_style().text_decoration(),
        layout_rust_proto::TextDecoration::LineThrough
    );

    // The literals React skips contribute nothing and are not errors.
    let t5 = by_id("t5");
    assert!(style_binding_keys(&t5).is_empty());
    assert_eq!(t5.layout_style().text_style().font_size().dp(), 16.0);
}

#[test]
fn test_unsupported_style_operands_are_ae1058() {
    let tsx = r##"
            const theme = { card: 1 };
            export default function App() {
                const [on, setOn] = useState(false);
                return (
                    <Box id="root">
                        <Box id="a" style={makeStyle(1)} />
                        <Box id="b" style={theme.card} />
                        <Box id="c" style={on ? { padding: 4 } : theme.card} />
                    </Box>
                );
            }
        "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let parity = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("styles.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    );
    assert!(parity.is_err(), "a style the compiler cannot lower must fail a parity build");
    let mut messages: Vec<String> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1058")
        .map(|d| d.message.clone())
        .collect();
    messages.sort();
    assert_eq!(messages.len(), 3, "{messages:?}");
    assert!(messages.iter().any(|m| m.contains("a call as a style value")), "{messages:?}");
    assert!(messages.iter().any(|m| m.contains("`theme.card` as a style value")), "{messages:?}");
    assert!(
        messages.iter().any(|m| m.contains("a condition whose branches are not all object literals or StyleSheet entries as a style value")),
        "{messages:?}"
    );
}

/// A bound style property is a typed `StyleOverride` whether it is written as
/// an attribute or inside `style`; the core no longer styles a node from a
/// string-keyed binding. A bound `style` key without a `StyleField` keeps its
/// binding (web renders it inline) and is AE1048, since mobile ignores it.
#[test]
fn test_bound_style_properties_are_overrides_and_untyped_ones_are_ae1048() {
    use aether_web_ssr::DiagnosticSeverity;
    let tsx = r##"
            export default function App() {
                const [on, setOn] = useState(false);
                const [tint, setTint] = useState('#ff0000');
                return (
                    <Box id="root">
                        <Box id="attr" backgroundColor={tint} />
                        <Box id="inline" style={{ opacity: on ? 1 : 0.5, flexBasis: on ? '50%' : '25%', gridAutoFlow: on ? 'dense' : 'row' }} />
                    </Box>
                );
            }
        "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("bound.tsx"), &mut sink).expect("compile");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let by_id = |id: &str| {
        root.children()
            .iter()
            .find(|c| c.id().to_str().unwrap() == id)
            .unwrap_or_else(|| panic!("no node {id}"))
    };

    let attr = by_id("attr");
    assert_eq!(style_binding_keys(&attr), vec!["background"]);
    assert!(attr.state_bindings().is_empty());

    let inline = by_id("inline");
    assert_eq!(style_binding_keys(&inline), vec!["opacity", "flexBasis", "gridAutoFlow"]);
    assert_eq!(inline.style_overrides().len(), 2);

    let ae1048: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1048").collect();
    assert!(ae1048.iter().any(|d| d.severity == DiagnosticSeverity::Warning
        && d.message.contains("'gridAutoFlow' cannot be bound to a runtime value")
        && d.span.length > 0));
    assert!(!ae1048.iter().any(|d| d.message.contains("'opacity'")));
    assert!(!ae1048.iter().any(|d| d.message.contains("'flexBasis'")));
}

/// A `borderStyle` bound to `solid` / `none` is the `borderWidth` binding
/// that draws the same border (`none` is width 0), not an untyped binding:
/// no AE1048, and only typed overrides. A switch to `dashed` has no typed
/// binding and stays AE1048.
#[test]
fn test_bound_border_style_solid_or_none_lowers_to_border_width() {
    let tsx = r##"
            export default function App() {
                const [on, setOn] = useState(false);
                return (
                    <Box id="root">
                        <Box id="bound" style={{ borderWidth: on ? 3 : 0, borderStyle: on ? 'solid' : 'none', borderColor: '#fff' }} />
                        <Box id="static" style={{ borderWidth: 2, borderStyle: on ? 'solid' : 'none' }} />
                        <Box id="dashed" style={{ borderWidth: 2, borderStyle: on ? 'dashed' : 'solid' }} />
                    </Box>
                );
            }
        "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("border_style.tsx"), &mut sink).expect("compile");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let by_id = |id: &str| {
        root.children()
            .iter()
            .find(|c| c.id().to_str().unwrap() == id)
            .unwrap_or_else(|| panic!("no node {id}"))
    };
    assert_eq!(style_binding_keys(&by_id("bound")), vec!["borderWidth"]);
    assert_eq!(style_binding_keys(&by_id("static")), vec!["borderWidth"]);
    let ae1048: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1048").collect();
    assert_eq!(ae1048.len(), 1, "{ae1048:?}");
    assert!(ae1048[0].message.contains("'borderStyle'"));
}

#[test]
fn test_dynamic_dual_edge_style_shorthands_expand_to_typed_overrides_without_ae1048() {
    let tsx = r##"
            export default function App() {
                const [on, setOn] = useState(false);
                return (
                    <Box id="root">
                        <Box id="inline" style={{ paddingHorizontal: on ? 24 : 16, marginVertical: on ? 12 : 4 }} />
                        <Box id="cond" style={[{ paddingHorizontal: 16 }, on && { paddingHorizontal: 24 }]} />
                        <Box id="attr" paddingHorizontal={on ? 24 : 16} />
                    </Box>
                );
            }
        "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb =
        compile_tsx_with_sink(tsx, Path::new("shorthand_bound.tsx"), &mut sink).expect("compile");
    assert!(
        !sink.diagnostics().iter().any(|d| d.code == "AE1048"),
        "expected no AE1048 diagnostics, got: {:?}",
        sink.diagnostics()
    );
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let by_id = |id: &str| {
        root.children()
            .iter()
            .find(|c| c.id().to_str().unwrap() == id)
            .unwrap_or_else(|| panic!("no node {id}"))
    };

    let inline = by_id("inline");
    assert_eq!(
        style_binding_keys(&inline),
        vec!["paddingLeft", "paddingRight", "marginTop", "marginBottom"]
    );
    assert!(inline.state_bindings().is_empty());

    let cond = by_id("cond");
    assert_eq!(style_binding_keys(&cond), vec!["paddingLeft", "paddingRight"]);
    assert_eq!(&binding_atoms(&cond, "paddingLeft")[2..], ["str:24", "str:16"]);
    assert_eq!(&binding_atoms(&cond, "paddingRight")[2..], ["str:24", "str:16"]);

    let attr = by_id("attr");
    assert_eq!(style_binding_keys(&attr), vec!["paddingLeft", "paddingRight"]);
    assert!(attr.state_bindings().is_empty());
}

/// The logical and two-value spellings of the dual-edge shorthands: a
/// one-value `paddingInline` is the physical pair (so a later dynamic edge
/// binding is not shadowed by a logical edge), a two-value one stays
/// logical (start / end flip in RTL), a two-value `paddingBlock` is top /
/// bottom, kebab-case keys bind like camelCase ones, and a value that may
/// be a two-token string keeps its string-keyed binding and is AE1048.
#[test]
fn test_dual_edge_shorthand_logical_and_two_value_edge_cases() {
    let tsx = r##"
            export default function App() {
                const [on, setOn] = useState(false);
                return (
                    <Box id="root">
                        <Box id="inl" style={[{ paddingInline: 16 }, on && { paddingInline: 24 }]} />
                        <Box id="two" style={{ paddingInline: '8px 16px', marginBlock: '2px 6px' }} />
                        <Box id="over" style={{ paddingStart: 4, paddingInline: 10 }} />
                        <Box id="kebab" style={{ 'padding-inline': on ? 24 : 16 }} />
                        <Box id="multi" style={{ paddingInline: on ? '8px 16px' : '4px' }} />
                    </Box>
                );
            }
        "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb =
        compile_tsx_with_sink(tsx, Path::new("shorthand_edges.tsx"), &mut sink).expect("compile");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let by_id = |id: &str| {
        root.children()
            .iter()
            .find(|c| c.id().to_str().unwrap() == id)
            .unwrap_or_else(|| panic!("no node {id}"))
    };

    let inl = by_id("inl");
    let p = inl.layout_style().padding();
    assert_eq!((p.left().dp(), p.right().dp()), (16.0, 16.0));
    assert!(!p.has_start() && !p.has_end(), "no logical edge shadows the bound pair");
    assert_eq!(style_binding_keys(&inl), vec!["paddingLeft", "paddingRight"]);
    assert_eq!(&binding_atoms(&inl, "paddingLeft")[2..], ["str:24", "str:16"]);

    let two = by_id("two");
    let p = two.layout_style().padding();
    assert_eq!((p.start().dp(), p.end().dp()), (8.0, 16.0));
    assert!(!p.has_left() && !p.has_right(), "a two-value inline shorthand stays logical");
    let m = two.layout_style().margin();
    assert_eq!((m.top().dp(), m.bottom().dp()), (2.0, 6.0));

    let over = by_id("over");
    let p = over.layout_style().padding();
    assert!(!p.has_start(), "a later paddingInline supersedes paddingStart");
    assert_eq!((p.left().dp(), p.right().dp()), (10.0, 10.0));

    let kebab = by_id("kebab");
    assert_eq!(style_binding_keys(&kebab), vec!["paddingLeft", "paddingRight"]);

    let multi = by_id("multi");
    assert!(multi.style_overrides().is_empty());
    assert_eq!(style_binding_keys(&multi), vec!["paddingInline"]);
    let ae1048: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1048").collect();
    assert_eq!(ae1048.len(), 1, "{ae1048:?}");
    assert!(ae1048[0].message.contains("'paddingInline'"), "{ae1048:?}");
}

#[test]
fn test_dynamic_inset_flex_place_and_alias_shorthands_lower_without_ae1048() {
    let tsx = r##"
            export default function App() {
                const [on, setOn] = useState(false);
                return (
                    <Box id="root">
                        <Box id="inset_node" style={[{ inset: 0 }, on && { inset: 8 }]} />
                        <Box id="flex_node" style={{ flex: on ? 1 : 0, placeItems: on ? 'center' : 'start', lineClamp: on ? 2 : 4, spacing: on ? 12 : 8 }} />
                        <Box id="flex_multi" style={{ flex: on ? '1 0 auto' : '0' }} />
                    </Box>
                );
            }
        "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("auto_lower.tsx"), &mut sink).expect("compile");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let by_id = |id: &str| {
        root.children()
            .iter()
            .find(|c| c.id().to_str().unwrap() == id)
            .unwrap_or_else(|| panic!("no node {id}"))
    };

    let inset_node = by_id("inset_node");
    assert_eq!(style_binding_keys(&inset_node), vec!["top", "right", "bottom", "left"]);
    assert_eq!(&binding_atoms(&inset_node, "top")[2..], ["str:8", "str:0"]);

    let flex_node = by_id("flex_node");
    assert_eq!(
        style_binding_keys(&flex_node),
        vec!["flexGrow", "alignItems", "justifyItems", "maxLines", "gap"]
    );
    assert!(flex_node.state_bindings().is_empty());

    let flex_multi = by_id("flex_multi");
    assert_eq!(style_binding_keys(&flex_multi), vec!["flexGrow", "flexShrink", "flexBasis"]);
    assert!(flex_multi.state_bindings().is_empty());
    let ae1048: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1048").collect();
    assert!(ae1048.is_empty(), "{ae1048:?}");
}

#[test]
fn test_find_index_and_array_swap_lower_to_native_set_state() {
    let tsx = r##"
            export default function App() {
                const [tracks, setTracks] = useState([
                    { id: 1, title: 'One' },
                    { id: 2, title: 'Two' },
                ]);
                const moveUp = (id: number) => {
                    const idx = tracks.findIndex((t) => t.id === id);
                    if (idx > 0) {
                        const next = [...tracks];
                        const prev = next[idx - 1];
                        next[idx - 1] = next[idx];
                        next[idx] = prev;
                        setTracks(next);
                    }
                };
                return (
                    <Box id="root">
                        {tracks.map((track) => (
                            <Button key={track.id} id="up_btn" onClick={() => moveUp(track.id)}>
                                {track.title}
                            </Button>
                        ))}
                    </Box>
                );
            }
        "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("playlist.tsx"), &mut sink).expect("compile");
    let ae2101: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE2101").collect();
    assert!(ae2101.is_empty(), "moveUp should lower natively without AE2101: {ae2101:?}");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let each = screen.root().children().get(0).expect("repeater");
    let btn = each.children().get(0).expect("button");
    let action = btn.actions().get(0).expect("action");
    assert!(action.script_payload().is_empty());
    assert_eq!(action.commands().len(), 1);
    assert_eq!(action.commands().get(0).unwrap().r#type(), CommandType::SetState);
}

/// `style={keyStyle('#282E3D')}`: a local helper returning a style object is
/// the style it returns, its parameters substituted -- as `const s =
/// keyStyle(...)` already is -- rather than an AE1058.
#[test]
fn test_style_helper_call_returning_an_object_is_its_style() {
    let tsx = r##"
            export default function App() {
                const [on, setOn] = useState(false);
                const keyStyle = (bg: string) => ({ height: 48, borderRadius: 12, backgroundColor: bg });
                const pill = (active: boolean) => (active ? { padding: 8 } : { padding: 4 });
                return (
                    <Box id="root">
                        <Box id="a" style={keyStyle('#282E3D')} />
                        <Box id="b" style={pill(on)} />
                    </Box>
                );
            }
        "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("styles.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1058"), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).unwrap();
    let a = screen.root().children().get(0).unwrap();
    assert_eq!(a.layout_style().height().dp(), 48.0);
    let b = screen.root().children().get(1).unwrap();
    assert!(!style_binding_keys(&b).is_empty(), "the condition binds padding");
}

#[test]
fn test_static_template_literal_with_object_member_and_let_style_helper() {
    let tsx = r##"
        export default function App() {
            const [selected, setSelected] = useState(0);
            const theme = { bg: '#0f172a', border: '#334155' };
            const getOptionStyle = (idx: number) => {
                let borderColor = '#334155';
                let bgColor = '#1e293b';
                if (selected === idx) {
                    borderColor = '#10b981';
                    bgColor = '#064e3b';
                }
                return {
                    border: `2px solid ${borderColor}`,
                    backgroundColor: bgColor,
                };
            };
            return (
                <Box id="root" style={{ borderBottom: `1px solid ${theme.bg}` }}>
                    <Box id="opt" style={getOptionStyle(0)} />
                </Box>
            );
        }
    "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("styles.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(
        !sink.diagnostics().iter().any(|d| d.code == "AE1048" || d.code == "AE1058"),
        "unexpected style diagnostics: {:?}",
        sink.diagnostics()
    );
    let screen = UIScreen::parse(&pb).unwrap();
    let opt = screen.root().children().get(0).unwrap();
    assert_eq!(opt.layout_style().border().width(), 2.0);
    let keys = style_binding_keys(&opt);
    assert!(keys.contains(&"borderColor".to_string()), "expected borderColor override: {keys:?}");
    assert!(keys.contains(&"background".to_string()), "expected background override: {keys:?}");
}

#[test]
fn test_bound_border_whose_style_changes_stays_one_border_binding() {
    // No style field carries a bound `borderStyle`, so splitting
    // `2px dashed` / `1px solid` would leave the border style unset (no border).
    let tsx = r##"
        export default function App() {
            const [active, setActive] = useState(false);
            return (
                <Box id="root">
                    <Box id="item" style={{ border: active ? '2px dashed #2563eb' : '1px solid #e2e8f0' }} />
                </Box>
            );
        }
    "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("styles.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let screen = UIScreen::parse(&pb).unwrap();
    let item = screen.root().children().get(0).unwrap();
    let keys = style_binding_keys(&item);
    assert!(keys.contains(&"border".to_string()), "expected one border override: {keys:?}");
    assert!(!keys.contains(&"borderStyle".to_string()), "unexpected borderStyle: {keys:?}");
}

/// React semantics for optional style props and multi-case style helpers: spreading a `style`
/// prop the caller did not pass adds nothing (it is `undefined`), and a helper whose `switch`
/// returns a style per case binds each key to a ternary over all the cases.
#[test]
fn unpassed_style_props_and_switch_style_helpers_lower() {
    let tsx = r##"
            function Card({ title, style }) {
                return <Box id={title} style={{ padding: 12, backgroundColor: '#eeeeff', ...style }}><Text>{title}</Text></Box>;
            }
            export default function Screen() {
                const [items, setItems] = useState([{ id: 'x', status: 'In Stock' }]);
                const badge = (status) => {
                    switch (status) {
                        case 'In Stock':
                            return { backgroundColor: '#ECFDF5', color: '#065F46' };
                        case 'Low Stock':
                            return { backgroundColor: '#FFFBEB', color: '#92400E' };
                        default:
                            return { backgroundColor: '#F1F5F9', color: '#475569' };
                    }
                };
                return (
                    <Box id="root">
                        <Card title="plain" />
                        <Card title="tinted" style={{ backgroundColor: '#fde68a' }} />
                        {items.map((item) => {
                            const s = badge(item.status);
                            return <Text key={item.id} id="badge" style={{ padding: 4, ...s }}>{item.status}</Text>;
                        })}
                    </Box>
                );
            }
        "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let result = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("styles.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    );
    let errors: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1058").collect();
    assert!(errors.is_empty(), "{errors:?}");
    assert!(result.is_ok(), "{:?}", sink.diagnostics());
}

/// A `.map` callback that reads its index after a runtime `.filter` over a constant array is
/// left to the runtime repeater (which numbers the rows that remain) instead of refused.
#[test]
fn index_after_runtime_filter_uses_the_runtime_repeater() {
    let tsx = r##"
            const ITEMS = [{ title: 'Rust' }, { title: 'Dart' }, { title: 'Swift' }];
            export default function Feed() {
                const [q, setQ] = useState('');
                return (
                    <Box id="root">
                        {ITEMS.filter((it) => it.title.includes(q)).map((it, i) => (
                            <Text key={it.title}>{(i + 1) + '. ' + it.title}</Text>
                        ))}
                    </Box>
                );
            }
        "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let result = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("feed.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    );
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1058"), "{:?}", sink.diagnostics());
    assert!(result.is_ok(), "{:?}", sink.diagnostics());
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

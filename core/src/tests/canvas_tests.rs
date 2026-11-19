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

//! Canvas frames, dirty phases, the JNI bridge and typed built-in node types.

use super::*;

#[cfg(feature = "boa_scripting")]
#[test]
fn canvas_draw_fn_from_script_module_produces_display_list() {
    let mut canvas = layout_rust_proto::UINode::new();
    canvas.set_id("canvas_2d_core");
    canvas.set_type(layout_rust_proto::NodeType::Canvas);
    let mut cfg = layout_rust_proto::Canvas2DConfig::new();
    cfg.set_draw_fn("drawCoreTestCanvas");
    canvas.set_canvas_2d(cfg);
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);
    root.children_mut().push(canvas);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("canvas_core_test");
    screen.set_script_module(
            "function drawCoreTestCanvas(ctx, f) { ctx.fillStyle = '#00ff00'; ctx.fillRect(10, 10, 80, 40); }",
        );
    screen.set_root(root);
    let bytes = screen.serialize().unwrap();

    let state_store = std::sync::Arc::new(StateStore::new());
    let viewport = AetherHostState::new();
    *viewport.state_store.lock().unwrap() = Some(state_store.clone());
    crate::upb_parser::apply_serialized_layout(&bytes, &viewport, state_store, None).unwrap();

    let handle = {
        let tree = viewport.render_tree.load();
        tree.as_ref().expect("render tree").find_by_id("canvas_2d_core")
    };
    let ae2d = viewport
        .eval_canvas_display_list(handle, 200.0, 100.0, 1.0, 0.0, 0.016, 0.0, 0.0, false, true);
    assert!(ae2d.len() > crate::canvas2d::AE2D_HEADER_BYTES, "got {} bytes", ae2d.len());
}

/// `take_dirty_phases` unions the phases of every publish since the last take, forgets
/// what it returns, and reads an unrecorded handle as `STYLE_PHASE_ALL`.
#[test]
fn take_dirty_phases_unions_and_forgets() {
    use crate::token_resolver::{STYLE_PHASE_ALL, STYLE_PHASE_LAYOUT, STYLE_PHASE_PAINT};
    use crate::upb_node_tree::{NodeHandle, TreeDelta, UpbNodeTree};
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("dirty_phases");
    screen.set_root(root);
    let tree = UpbNodeTree::parse(&screen.serialize().unwrap()).unwrap();
    let viewport = AetherHostState::new();
    viewport.swap_tree(Some(tree));
    let tree = viewport.render_tree.load_full().unwrap();
    let delta = |handles: Vec<NodeHandle>, phases: Vec<u8>| TreeDelta {
        changed_handles: handles,
        revision: 1,
        changed_phases: phases,
    };
    viewport.record_dirty_phases(&tree, &delta(vec![10, 11], vec![STYLE_PHASE_PAINT; 2]));
    viewport.record_dirty_phases(&tree, &delta(vec![11], vec![STYLE_PHASE_LAYOUT]));
    assert_eq!(
        viewport.take_dirty_phases(&[10, 11, 12]),
        vec![STYLE_PHASE_PAINT, STYLE_PHASE_LAYOUT | STYLE_PHASE_PAINT, STYLE_PHASE_ALL]
    );
    assert_eq!(viewport.take_dirty_phases(&[10]), vec![STYLE_PHASE_ALL], "taken once");
    // A delta without phases (an older producer) is ALL.
    viewport.record_dirty_phases(&tree, &delta(vec![13], vec![]));
    assert_eq!(viewport.take_dirty_phases(&[13]), vec![STYLE_PHASE_ALL]);
}

/// A draw that throws keeps the previous frame on screen (web parity)
/// instead of returning nothing, which iOS / Android drew as a blank frame.
#[cfg(feature = "boa_scripting")]
#[test]
fn failed_canvas_draw_keeps_previous_frame() {
    let canvas = |id: &str, draw_fn: &str| {
        let mut node = layout_rust_proto::UINode::new();
        node.set_id(id);
        node.set_type(layout_rust_proto::NodeType::Canvas);
        let mut cfg = layout_rust_proto::Canvas2DConfig::new();
        cfg.set_draw_fn(draw_fn);
        node.set_canvas_2d(cfg);
        node
    };
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);
    root.children_mut().push(canvas("keep_prev_canvas", "drawKeepPrev"));
    root.children_mut().push(canvas("always_throws_canvas", "drawAlwaysThrows"));
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("canvas_keep_previous_test");
    screen.set_script_module(
        "function drawKeepPrev(ctx, f) { \
               if (f.t > 0.5) { throw new Error('boom'); } \
               ctx.fillStyle = '#ff0000'; ctx.fillRect(0, 0, 10 + f.t, 10); } \
             function drawAlwaysThrows(ctx, f) { throw new Error('boom'); }",
    );
    screen.set_root(root);
    let bytes = screen.serialize().unwrap();

    let state_store = std::sync::Arc::new(StateStore::new());
    let viewport = AetherHostState::new();
    *viewport.state_store.lock().unwrap() = Some(state_store.clone());
    crate::upb_parser::apply_serialized_layout(&bytes, &viewport, state_store, None).unwrap();
    let handle = |id: &str| {
        let tree = viewport.render_tree.load();
        tree.as_ref().expect("render tree").find_by_id(id)
    };
    let eval = |id: &str, t: f64| {
        viewport.eval_canvas_display_list(
            handle(id),
            200.0,
            100.0,
            1.0,
            t,
            0.016,
            0.0,
            0.0,
            false,
            true,
        )
    };

    let good = eval("keep_prev_canvas", 0.25);
    assert!(good.len() > crate::canvas2d::AE2D_HEADER_BYTES, "got {} bytes", good.len());
    assert_eq!(eval("keep_prev_canvas", 1.0), good, "a throwing draw keeps the last frame");
    assert!(eval("always_throws_canvas", 0.0).is_empty(), "no frame yet: nothing to keep");
}

/// An animating canvas is pipelined: after the first (synchronous) frame,
/// each call returns the newest finished frame at once and the tick it
/// posts shows up on a later call.
#[cfg(feature = "boa_scripting")]
#[test]
fn animating_canvas_tick_is_pipelined() {
    let mut node = layout_rust_proto::UINode::new();
    node.set_id("pipelined_canvas");
    node.set_type(layout_rust_proto::NodeType::Canvas);
    let mut cfg = layout_rust_proto::Canvas2DConfig::new();
    cfg.set_draw_fn("drawPipelined");
    cfg.set_animate(true);
    node.set_canvas_2d(cfg);
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);
    root.children_mut().push(node);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("canvas_pipelined_test");
    screen
        .set_script_module("function drawPipelined(ctx, f) { ctx.fillRect(0, 0, 10 + f.t, 10); }");
    screen.set_root(root);
    let bytes = screen.serialize().unwrap();

    let state_store = std::sync::Arc::new(StateStore::new());
    let viewport = AetherHostState::new();
    *viewport.state_store.lock().unwrap() = Some(state_store.clone());
    crate::upb_parser::apply_serialized_layout(&bytes, &viewport, state_store, None).unwrap();
    let handle =
        viewport.render_tree.load().as_ref().expect("render tree").find_by_id("pipelined_canvas");
    let eval = |t: f64| {
        viewport
            .eval_canvas_display_list(handle, 200.0, 100.0, 1.0, t, 0.016, 0.0, 0.0, false, true)
    };

    BoaRuntime::set_canvas_animating(true);
    let first = eval(1.0);
    assert!(first.len() > crate::canvas2d::AE2D_HEADER_BYTES, "got {} bytes", first.len());
    // Returns the frame already published and posts the t = 2 tick.
    assert_eq!(eval(2.0), first, "a pipelined call returns the newest finished frame");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut latest = first.clone();
    while latest == first && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
        latest = BoaRuntime::last_canvas_frame(
            "canvas",
            &viewport.canvas_runtime_key("pipelined_canvas", true),
        )
        .unwrap_or_default();
    }
    assert_ne!(latest, first, "the posted tick publishes a new frame");
    assert_eq!(eval(3.0), latest, "the next call shows it");
    BoaRuntime::set_canvas_animating(false);
    assert!(!BoaRuntime::take_canvas_draw_durations_us().is_empty(), "draw durations recorded");
}

/// Two screens in their own viewports share the trusted realm, and here
/// both have a canvas with the same id. Each still draws its own module's
/// fn into its own frames, as does an untrusted draw of the same canvas --
/// pipelined or not, nothing is shared between them.
#[cfg(feature = "boa_scripting")]
#[test]
fn same_canvas_id_in_two_viewports_and_realms_never_shares_frames() {
    pub(super) fn screen(id: &str, draw_fn: &str, module: &str) -> Vec<u8> {
        let mut node = layout_rust_proto::UINode::new();
        node.set_id("shared_canvas");
        node.set_type(layout_rust_proto::NodeType::Canvas);
        let mut cfg = layout_rust_proto::Canvas2DConfig::new();
        cfg.set_draw_fn(draw_fn);
        cfg.set_animate(true);
        node.set_canvas_2d(cfg);
        let mut root = layout_rust_proto::UINode::new();
        root.set_id("root");
        root.set_type(layout_rust_proto::NodeType::Stack);
        root.children_mut().push(node);
        let mut screen = layout_rust_proto::UIScreen::new();
        screen.set_screen_id(id);
        screen.set_script_module(module);
        screen.set_root(root);
        screen.serialize().unwrap()
    }
    let load = |bytes: Vec<u8>| {
        let store = std::sync::Arc::new(StateStore::new());
        let viewport = AetherHostState::new();
        *viewport.state_store.lock().unwrap() = Some(store.clone());
        crate::upb_parser::apply_serialized_layout(&bytes, &viewport, store, None).unwrap();
        let handle =
            viewport.render_tree.load().as_ref().expect("tree").find_by_id("shared_canvas");
        (viewport, handle)
    };
    let (a, ha) = load(screen(
        "realm_share_a",
        "drawShareA",
        "function drawShareA(ctx, f) { ctx.fillRect(0, 0, 11, 11); }",
    ));
    let (b, hb) = load(screen(
        "realm_share_b",
        "drawShareB",
        "function drawShareB(ctx, f) { ctx.fillRect(0, 0, 22, 22); ctx.fillRect(1, 1, 2, 2); }",
    ));
    let eval = |vp: &AetherHostState, h: i64, t: f64, trusted: bool| {
        vp.eval_canvas_display_list(h, 200.0, 100.0, 1.0, t, 0.016, 0.0, 0.0, false, trusted)
    };

    let a0 = eval(&a, ha, 0.0, true);
    let b0 = eval(&b, hb, 0.0, true);
    let a_untrusted = eval(&a, ha, 0.0, false);
    assert!(a0.len() > crate::canvas2d::AE2D_HEADER_BYTES, "a: {} bytes", a0.len());
    assert!(b0.len() > a0.len(), "b draws its own (longer) fn: {} vs {}", b0.len(), a0.len());
    assert_eq!(a_untrusted, a0, "the untrusted realm loads a's module and draws the same");

    BoaRuntime::set_canvas_animating(true);
    for i in 1..20 {
        let t = i as f64;
        assert_eq!(eval(&a, ha, t, true), a0, "a never shows b's frame");
        assert_eq!(eval(&b, hb, t, true), b0, "b never shows a's frame");
        assert_eq!(eval(&a, ha, t, false), a0, "untrusted a never shows another frame");
    }
    BoaRuntime::set_canvas_animating(false);
    let _ = BoaRuntime::take_canvas_draw_durations_us();
}
use aether_web_ssr;
use aether_web_ssr::layout_rust_proto;

#[test]
fn can_apply_keys_inline_bounds_ui_thread_work() {
    let viewport = AetherHostState::new();
    let binding = |i: usize| ReactiveBinding {
        node_id: format!("n{i}"),
        attribute_name: "text".to_string(),
        expression_ast: std::sync::Arc::new(ProtoExpr::new()),
        ident_name: None,
        phases: crate::token_resolver::STYLE_PHASE_ALL,
        local_variables: None,
    };
    {
        let mut ast = viewport.reactive_ast_bindings.lock_recover();
        ast.insert("small".to_string(), (0..3).map(binding).collect());
        ast.insert(
            "wide".to_string(),
            (0..=AetherHostState::INLINE_APPLY_MAX_WORK).map(binding).collect(),
        );
        ast.insert(
            "half".to_string(),
            (0..AetherHostState::INLINE_APPLY_MAX_WORK / 2 + 1).map(binding).collect(),
        );
        ast.insert(
            "half2".to_string(),
            (0..AetherHostState::INLINE_APPLY_MAX_WORK / 2 + 1).map(binding).collect(),
        );
        let mut repeaters = viewport.reactive_repeater_bindings.lock_recover();
        repeaters.insert(
            "items".to_string(),
            vec![RepeaterBinding {
                node_id: "each".to_string(),
                items_state_key: "items".to_string(),
                item_variable_name: "item".to_string(),
                index_variable_name: String::new(),
                filter: None,
                template: std::sync::Arc::new(layout_rust_proto::UINode::new()),
                instance_id_prefix: String::new(),
                outer_scope: std::sync::Arc::new(HashMap::new()),
                window: RepeaterBinding::unbounded_window(),
                compiled_template: RepeaterBinding::empty_compiled_template(),
            }],
        );
    }
    let keys = |ks: &[&str]| ks.iter().map(|k| k.to_string()).collect::<Vec<_>>();

    assert!(viewport.can_apply_keys_inline(&[]));
    assert!(viewport.can_apply_keys_inline(&keys(&["small", "unbound", "sys.dir"])));
    assert!(viewport.can_apply_keys_inline(&keys(&["class.card.active"])));
    assert!(viewport.can_apply_keys_inline(&keys(&["half"])));
    // Structural (repeater) work never runs inline, however small.
    assert!(!viewport.can_apply_keys_inline(&keys(&["items"])));
    assert!(!viewport.can_apply_keys_inline(&keys(&["small", "items"])));
    // Fan-out is summed across keys.
    assert!(!viewport.can_apply_keys_inline(&keys(&["wide"])));
    assert!(!viewport.can_apply_keys_inline(&keys(&["half", "half2"])));
    let many: Vec<String> =
        (0..=AetherHostState::INLINE_APPLY_MAX_WORK).map(|i| format!("k{i}")).collect();
    assert!(!viewport.can_apply_keys_inline(&many), "batch size alone is bounded");
    // A table held by another reconcile answers false instead of blocking the UI thread.
    let _held = viewport.reactive_ast_bindings.lock_recover();
    assert!(!viewport.can_apply_keys_inline(&keys(&["small"])));
}

/// The JNI boundary must contain no panic sites.
///
/// This is the invariant that actually protects the app. Every entry point
/// in `jni_bridge.rs` is `extern "system"`, so Rust inserts an abort shim
/// at the boundary and a panic there kills the process under *either*
/// panic strategy -- `-Cpanic=unwind` does not help, and
/// `catch_ffi_boundary` is not wired to any of them.
///
/// A source scan is a blunt instrument, but it is the only kind of check
/// available here: `jni_bridge.rs` is JNI-gated, so no Rust test target
/// compiles it, and there is no JVM in this test to call it through. The
/// file is supplied via `compile_data` purely so this test can read it.
///
/// If this fires, do not add an allowlist entry -- use the helpers at the
/// top of `jni_bridge.rs` (`report_jni_failure`, `bytes_to_jbytearray`,
/// `jbytearray_to_vec`, `jarray_to_pairs`) or `LockRecover`, all of which
/// degrade instead of aborting.
#[test]
fn jni_bridge_declares_no_panic_sites() {
    let sources: &[(&str, &str)] = &[
        ("jni_bridge.rs", include_str!("../jni_bridge.rs")),
        ("jni_state_and_callbacks.rs", include_str!("../jni_state_and_callbacks.rs")),
        ("jni_viewport_and_cache.rs", include_str!("../jni_viewport_and_cache.rs")),
        ("jni_onload.rs", include_str!("../jni_onload.rs")),
        #[cfg(not(jni))]
        ("c_bridge.rs", include_str!("../c_bridge.rs")),
        ("ast_evaluator.rs", include_str!("../ast_evaluator.rs")),
        ("lib.rs", include_str!("../lib.rs")),
        ("state_store.rs", include_str!("../state_store.rs")),
        ("state_store_eval.rs", include_str!("../state_store_eval.rs")),
        ("router_and_aot.rs", include_str!("../router_and_aot.rs")),
        ("node_attrs.rs", include_str!("../node_attrs.rs")),
        ("viewport_state.rs", include_str!("../viewport_state.rs")),
        ("viewport_updates.rs", include_str!("../viewport_updates.rs")),
        ("layout_cache.rs", include_str!("../layout_cache.rs")),
        ("upb_parser.rs", include_str!("../upb_parser.rs")),
        ("upb_repeater_compiled.rs", include_str!("../upb_repeater_compiled.rs")),
        ("upb_repeater_diff.rs", include_str!("../upb_repeater_diff.rs")),
        ("upb_tree_patches.rs", include_str!("../upb_tree_patches.rs")),
        ("pre_derived_cache.rs", include_str!("../pre_derived_cache.rs")),
    ];
    let mut offenders = Vec::new();

    for (file_name, src) in sources {
        for (idx, line) in src.lines().enumerate() {
            if line.trim_start().starts_with("#[cfg(test)]") {
                break;
            }
            let code = match line.split_once("//") {
                // Only strip when the `//` starts the comment, so a `//` inside
                // a JNI type signature string is not mistaken for one.
                Some((before, _)) if !before.contains('"') => before,
                _ => line,
            };
            let trimmed = code.trim_start();
            if trimmed.starts_with('*') || trimmed.starts_with("///") {
                continue;
            }
            // `unwrap_or`, `unwrap_or_else` and `unwrap_or_default` are fine --
            // they are the non-panicking forms.
            let bare_unwrap = code.contains(".unwrap()");
            let expect = code.contains(".expect(");
            let explicit = code.contains("panic!(")
                || code.contains("todo!(")
                || code.contains("unimplemented!(")
                || code.contains("unreachable!(");
            if bare_unwrap || expect || explicit {
                offenders.push(format!("  {}:{}: {}", file_name, idx + 1, line.trim()));
            }
        }
    }

    assert!(
        offenders.is_empty(),
        "Core FFI & evaluation production files must not panic; a panic in an \
             `extern \"system\"` function aborts the host app regardless of the panic strategy. \
             Found {} panic site(s):\n{}",
        offenders.len(),
        offenders.join("\n"),
    );
}

/// Attributes never write the node's style: a legacy string-keyed style binding is ignored
/// for styling (bound style properties are `StyleOverride`s), not parsed into an own
/// `layout_style` or leaked into `component_props`. Fixture-built nodes (`create_proto_node`)
/// do not lower style keys either: styles reach native clients only through the linker.
/// The built-ins added as `NodeType` 33..=37 round-trip through `ClientNodeType` (the
/// uniffi enum the clients switch over) instead of falling back to `Box`.
#[test]
fn client_node_type_round_trips_the_typed_builtins() {
    use layout_rust_proto::NodeType;
    for (proto, client) in [
        (NodeType::Audio, ClientNodeType::Audio),
        (NodeType::Icon, ClientNodeType::Icon),
        (NodeType::SegmentedControl, ClientNodeType::SegmentedControl),
        (NodeType::AppBar, ClientNodeType::AppBar),
        (NodeType::DialogActions, ClientNodeType::DialogActions),
    ] {
        assert_eq!(ClientNodeType::from(proto), client);
        assert_eq!(ClientNodeType::from_i32(i32::from(proto)), client);
        assert_eq!(client.clone() as i32, i32::from(proto));
        let n = create_proto_node(
            "n",
            client.clone(),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
        );
        assert_eq!(n.r#type(), proto);
    }
}

/// A single `value` / `text` attribute patch on a typed built-in component takes the
/// component path and lands exactly as on a `CUSTOM`.
#[test]
fn single_text_attribute_patch_treats_typed_builtins_like_components() {
    let attrs: HashMap<String, String> =
        [("value".to_string(), "x".to_string())].into_iter().collect();
    let patched = |t: layout_rust_proto::NodeType| {
        let mut node = layout_rust_proto::UINode::new();
        node.set_type(t);
        apply_attributes_to_proto_node(
            node.as_mut(),
            &attrs,
            &HashMap::new(),
            &HashMap::new(),
            false,
        );
        node.text_value().to_str().unwrap_or("").to_string()
    };
    use layout_rust_proto::NodeType;
    for typed in [
        NodeType::Audio,
        NodeType::SegmentedControl,
        NodeType::AppBar,
        NodeType::DialogActions,
        NodeType::LazyView,
    ] {
        assert_eq!(patched(typed), patched(NodeType::Custom), "{typed:?}");
    }
    assert_eq!(patched(NodeType::Text), "x");
}

#[test]
fn test_style_attribute_keys_never_create_an_own_style() {
    let attributes: HashMap<String, String> =
        [("backgroundColor", "#ff0000"), ("width", "12px"), ("opacity", "0.5"), ("data-row", "3")]
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
    let mut node = layout_rust_proto::UINode::new();
    node.set_type(layout_rust_proto::NodeType::Box);
    apply_attributes_to_proto_node(
        node.as_mut(),
        &attributes,
        &HashMap::new(),
        &HashMap::new(),
        false,
    );
    assert!(!node.has_layout_style(), "a bound style key must not create an own style");
    assert!(node.component_props().is_empty());
    assert_eq!(node.data_attributes().len(), 1);

    let built =
        create_proto_node("n1", ClientNodeType::Box, &attributes, &HashMap::new(), &HashMap::new());
    assert!(!built.has_layout_style(), "a fixture style key must not create an own style");
}

/// A linked node's bound `dir` lands on an own copy of its set's style (the set's background
/// survives), and a stray legacy `backgroundColor` binding next to it styles nothing.
#[test]
fn test_bound_dir_keeps_the_set_and_a_legacy_style_binding_is_ignored() {
    use protobuf::Serialize as _;
    let mut sheet = layout_rust_proto::StyleSheet::new();
    let mut cls = layout_rust_proto::StyleClass::new();
    cls.set_class_name("card");
    let mut ls = layout_rust_proto::LayoutStyle::new();
    ls.background_color_mut().set_argb(0xFF112233);
    cls.set_base_style(ls);
    sheet.classes_mut().push(cls);

    let ident = |name: &str| {
        let mut e = ProtoExpr::new();
        let mut ident = ProtoIdent::new();
        ident.set_name(name);
        e.set_ident_expr(ident);
        e
    };
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("lb");
    root.set_type(layout_rust_proto::NodeType::Box);
    root.class_selectors_mut().push("card");
    for (key, state) in [("backgroundColor", "bg"), ("dir", "d")] {
        let mut b = layout_rust_proto::StateBinding::new();
        b.set_key(key);
        b.set_ast(ident(state));
        root.state_bindings_mut().push(b);
    }
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_root(root);
    let _styles = link_and_load_styles(&sheet, &mut screen, "bound_dir_test");

    let state_store = std::sync::Arc::new(StateStore::new());
    state_store.set_state("bg".to_string(), "#ff0000".to_string());
    state_store.set_state("d".to_string(), "rtl".to_string());
    let viewport = AetherHostState::new();
    *viewport.state_store.lock().unwrap() = Some(state_store.clone());
    crate::upb_parser::apply_serialized_layout(
        &screen.serialize().unwrap(),
        &viewport,
        state_store.clone(),
        None,
    )
    .unwrap();

    let n0 = viewport.get_node_proto("lb").unwrap();
    assert_eq!(n0.layout_style().layout_direction(), layout_rust_proto::LayoutDirection::Rtl);
    assert_eq!(n0.layout_style().background_color().argb(), 0xFF112233);

    viewport
        .apply_data_update(HashMap::from([
            ("d".to_string(), "ltr".to_string()),
            ("bg".to_string(), "#00ff00".to_string()),
        ]))
        .unwrap();
    let n1 = viewport.get_node_proto("lb").unwrap();
    assert_eq!(n1.layout_style().layout_direction(), layout_rust_proto::LayoutDirection::Ltr);
    assert_eq!(n1.layout_style().background_color().argb(), 0xFF112233);
}

/// An `enumerated` override of a node with a `StyleSwitch` is not applied: the selected case
/// already carries its value, so applying it again would only make a needless own style.
#[test]
fn test_enumerated_overrides_of_a_switch_node_are_skipped() {
    let field = layout_rust_proto::StyleField::Opacity;
    let attrs = HashMap::from([(style_override_attr(field), "0.5".to_string())]);
    let node_with = |enumerated: bool, switched: bool| {
        let mut node = layout_rust_proto::UINode::new();
        let mut o = layout_rust_proto::StyleOverride::new();
        o.set_field(field);
        o.set_enumerated(enumerated);
        node.style_overrides_mut().push(o);
        if switched {
            node.style_switch_mut().cases_mut().push(layout_rust_proto::StyleCase::new());
        }
        node
    };
    let mut skipped = node_with(true, true);
    AetherHostState::apply_style_overrides(skipped.as_mut(), &attrs);
    assert!(!skipped.has_layout_style());
    assert!(skipped.applied_style_overrides().is_empty());
    for (enumerated, switched) in [(false, true), (true, false)] {
        let mut applied = node_with(enumerated, switched);
        AetherHostState::apply_style_overrides(applied.as_mut(), &attrs);
        assert_eq!(applied.layout_style().opacity(), 0.5, "{enumerated} {switched}");
    }
}

#[cfg(feature = "boa_scripting")]
#[test]
fn canvas_is_point_in_path_supports_transforms_fill_rules_and_curves() {
    let mut canvas = layout_rust_proto::UINode::new();
    canvas.set_id("hit_canvas");
    canvas.set_type(layout_rust_proto::NodeType::Canvas);
    let mut cfg = layout_rust_proto::Canvas2DConfig::new();
    cfg.set_draw_fn("drawHitTest");
    canvas.set_canvas_2d(cfg);
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);
    root.children_mut().push(canvas);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("canvas_hit_test_screen");
    screen.set_script_module(
        r#"
        function drawHitTest(ctx) {
          // 1. Transformed rect: [10, 10, 20, 20] under translate(40, 5) * scale(2, 2)
          //    maps to [60, 25] .. [100, 65] in canvas backing coordinates.
          ctx.save();
          ctx.translate(40, 5);
          ctx.scale(2, 2);
          ctx.beginPath();
          ctx.rect(10, 10, 20, 20);
          ctx.restore();
          if (!ctx.isPointInPath(80, 45)) throw new Error('inside transformed rect');
          if (ctx.isPointInPath(20, 20)) throw new Error('untransformed coords should miss');
          if (ctx.isPointInPath(NaN, 45) || ctx.isPointInPath(80, NaN)) {
            throw new Error('NaN coords must return false');
          }

          // 2. Concentric CW subpaths: hole under evenodd, filled under nonzero.
          ctx.beginPath();
          ctx.rect(0, 0, 100, 100);
          ctx.rect(25, 25, 50, 50);
          if (!ctx.isPointInPath(50, 50, 'nonzero')) throw new Error('nonzero center');
          if (ctx.isPointInPath(50, 50, 'evenodd')) throw new Error('evenodd hole');
          if (!ctx.isPointInPath(10, 10, 'evenodd')) throw new Error('evenodd ring');

          // 3. Arc + drawPath curves.
          ctx.beginPath();
          ctx.arc(50, 50, 20, 0, Math.PI * 2);
          if (!ctx.isPointInPath(50, 50)) throw new Error('arc center');
          if (ctx.isPointInPath(80, 80)) throw new Error('arc outside');

          ctx.beginPath();
          ctx.drawPath('M 0 0 L 40 0 Q 60 20 40 40 L 0 40 Z');
          if (!ctx.isPointInPath(45, 20)) throw new Error('quad bulge');

          ctx.fillStyle = '#00aa55';
          ctx.fillRect(0, 0, 12, 12);
        }
        "#,
    );
    screen.set_root(root);
    let bytes = screen.serialize().unwrap();

    let state_store = std::sync::Arc::new(StateStore::new());
    let viewport = AetherHostState::new();
    *viewport.state_store.lock().unwrap() = Some(state_store.clone());
    crate::upb_parser::apply_serialized_layout(&bytes, &viewport, state_store, None).unwrap();

    let handle =
        viewport.render_tree.load().as_ref().expect("render tree").find_by_id("hit_canvas");
    let ae2d = viewport
        .eval_canvas_display_list(handle, 200.0, 120.0, 1.0, 0.0, 0.016, 0.0, 0.0, false, true);
    assert!(
        ae2d.len() > crate::canvas2d::AE2D_HEADER_BYTES,
        "drawHitTest threw or produced empty list"
    );
}

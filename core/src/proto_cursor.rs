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

//! The UniFFI surface that keeps the Swift SDK free of a protobuf runtime.
//!
//! Android already works this way: every protocol message the Kotlin SDK reads
//! is parsed here, in UPB, and handed across JNI in the compact cursor format
//! of `cursor_codec`; the few messages it writes are assembled here too. These
//! entry points give the Swift SDK the same arrangement over UniFFI. Swift
//! reads the cursor with `UpbBinaryCursor` (`ClientProtocol.swift`), so Swift
//! and Kotlin share one wire contract and one set of writers.
//!
//! Two shapes here are iOS-only, because the Swift renderer reads more of them
//! than Android's does: `ProtoCursorKind::SvgScene` (the static SVG renderer's
//! view of a node's `svg_element`) and `aether_expr_reads` (the dependency walk
//! over a binding's CEL AST, which needs list, struct and comprehension nodes
//! the shared expression cursor deliberately omits).

use crate::cursor_codec as cc;
use crate::layout_rust_proto as lp;
use crate::{ExprKindOneof, ProtoExpr, ProtoExprView};
use protobuf::{Parse, Serialize};

/// Which protocol message `aether_proto_to_cursor` is decoding.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Enum)
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtoCursorKind {
    /// `Command`, written by `cursor_codec::write_command`.
    Command,
    /// `Action`, written by `cursor_codec::write_action`.
    Action,
    /// `google.api.expr.v1alpha1.Expr`, written by `cursor_codec::write_expr`.
    Expr,
    /// `LiteralValue`, written by `cursor_codec::write_literal_value`.
    LiteralValue,
    /// `PluginCall`, written by `cursor_codec::write_plugin_call`.
    PluginCall,
    /// `ScriptExecutionResponse`, written by
    /// `cursor_codec::write_script_execution_response`.
    ScriptExecutionResponse,
    /// A whole `UINode`, reduced to the parts the static SVG renderer reads:
    /// its own `svg_element` and each child's. See `write_svg_scene`.
    SvgScene,
}

fn to_vec<T: AsRef<[u8]>>(bytes: T) -> Vec<u8> {
    bytes.as_ref().to_vec()
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Decodes `bytes` as the message `kind` names and re-encodes it in the cursor
/// format the Swift `Client*` readers consume. `None` when `bytes` does not
/// parse as that message.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_proto_to_cursor(kind: ProtoCursorKind, bytes: Vec<u8>) -> Option<Vec<u8>> {
    let mut buf = Vec::with_capacity(bytes.len() + 16);
    match kind {
        ProtoCursorKind::Command => {
            let msg = <lp::Command as Parse>::parse(&bytes).ok()?;
            cc::write_command(&mut buf, msg.as_view());
        }
        ProtoCursorKind::Action => {
            let msg = <lp::Action as Parse>::parse(&bytes).ok()?;
            cc::write_action(&mut buf, msg.as_view());
        }
        ProtoCursorKind::Expr => {
            let msg = <ProtoExpr as Parse>::parse(&bytes).ok()?;
            cc::write_expr(&mut buf, msg.as_view());
        }
        ProtoCursorKind::LiteralValue => {
            let msg = <lp::LiteralValue as Parse>::parse(&bytes).ok()?;
            cc::write_literal_value(&mut buf, msg.as_view());
        }
        ProtoCursorKind::PluginCall => {
            let msg = <lp::PluginCall as Parse>::parse(&bytes).ok()?;
            cc::write_plugin_call(&mut buf, msg.as_view());
        }
        ProtoCursorKind::ScriptExecutionResponse => {
            let msg = <lp::ScriptExecutionResponse as Parse>::parse(&bytes).ok()?;
            cc::write_script_execution_response(&mut buf, msg.as_view());
        }
        ProtoCursorKind::SvgScene => {
            let msg = <lp::UINode as Parse>::parse(&bytes).ok()?;
            write_svg_scene(&mut buf, msg.as_view());
        }
    }
    Some(buf)
}

/// `bool has_svg_element`, the element when present, then `i32 count` and, per
/// child, `bool has_svg_element` and the element when present.
fn write_svg_scene(buf: &mut Vec<u8>, node: lp::UINodeView<'_>) {
    let has = node.has_svg_element();
    cc::write_bool(buf, has);
    if has {
        write_static_svg_element(buf, node.svg_element());
    }
    let children = node.children();
    cc::write_i32(buf, children.len() as i32);
    for child in children.iter() {
        let has_child = child.has_svg_element();
        cc::write_bool(buf, has_child);
        if has_child {
            write_static_svg_element(buf, child.svg_element());
        }
    }
}

/// The static renderer's view of one `SvgElement`: `i32 type`, `str view_box`,
/// `bool animate`, `bool needs_ae2d_attributes`, eighteen nullable expressions
/// (`x y width height rx ry cx cy r x1 y1 x2 y2 d points fill stroke
/// stroke_width`), then `i32 count` children, recursively.
///
/// `needs_ae2d_attributes` folds every presentation attribute the static
/// renderer cannot draw (transforms, opacities, dashes, clip paths, non-default
/// caps and joins, `evenodd`) into one flag, so the Swift side does not need to carry each
/// of them just to decide to hand the element to AE2D.
fn write_static_svg_element(buf: &mut Vec<u8>, svg: lp::SvgElementView<'_>) {
    cc::write_i32(buf, i32::from(svg.r#type()));
    cc::write_str(buf, svg.view_box().as_bytes());
    cc::write_str(buf, svg.preserve_aspect_ratio().as_bytes());
    cc::write_bool(buf, svg.animate());
    let needs_ae2d = svg.has_transform()
        || svg.has_opacity()
        || svg.has_fill_opacity()
        || svg.has_stroke_opacity()
        || svg.has_stroke_dasharray()
        || svg.has_stroke_dashoffset()
        || svg.has_progress()
        || svg.has_playback_speed()
        || svg.has_progress_start()
        || svg.has_progress_end()
        || svg.has_playback_state()
        || !svg.clip_path_ref().is_empty()
        || i32::from(svg.stroke_linecap()) != 0
        || i32::from(svg.stroke_linejoin()) != 0
        || svg.fill_rule().to_str().is_ok_and(|r| r.trim().eq_ignore_ascii_case("evenodd"));
    cc::write_bool(buf, needs_ae2d);
    cc::write_nullable_expr(buf, svg.has_x(), svg.x());
    cc::write_nullable_expr(buf, svg.has_y(), svg.y());
    cc::write_nullable_expr(buf, svg.has_width(), svg.width());
    cc::write_nullable_expr(buf, svg.has_height(), svg.height());
    cc::write_nullable_expr(buf, svg.has_rx(), svg.rx());
    cc::write_nullable_expr(buf, svg.has_ry(), svg.ry());
    cc::write_nullable_expr(buf, svg.has_cx(), svg.cx());
    cc::write_nullable_expr(buf, svg.has_cy(), svg.cy());
    cc::write_nullable_expr(buf, svg.has_r(), svg.r());
    cc::write_nullable_expr(buf, svg.has_x1(), svg.x1());
    cc::write_nullable_expr(buf, svg.has_y1(), svg.y1());
    cc::write_nullable_expr(buf, svg.has_x2(), svg.x2());
    cc::write_nullable_expr(buf, svg.has_y2(), svg.y2());
    cc::write_nullable_expr(buf, svg.has_d(), svg.d());
    cc::write_nullable_expr(buf, svg.has_points(), svg.points());
    cc::write_nullable_expr(buf, svg.has_fill(), svg.fill());
    cc::write_nullable_expr(buf, svg.has_stroke(), svg.stroke());
    cc::write_nullable_expr(buf, svg.has_stroke_width(), svg.stroke_width());
    let hit_regions = svg.hit_regions();
    cc::write_i32(buf, hit_regions.len() as i32);
    for region in hit_regions.iter() {
        cc::write_str(buf, region.id().as_bytes());
        cc::write_str(buf, region.kind().as_bytes());
        cc::write_str(buf, region.label().as_bytes());
        cc::write_f32(buf, region.x());
        cc::write_f32(buf, region.y());
        cc::write_f32(buf, region.width());
        cc::write_f32(buf, region.height());
        cc::write_str(buf, region.callback().as_bytes());
        cc::write_str(buf, region.tooltip().as_bytes());
        // Outline: stroke slop, then the float count and floats (STATE_SEMANTICS §16.1).
        cc::write_f32(buf, region.stroke_slop());
        let polygon = region.polygon();
        cc::write_i32(buf, polygon.len() as i32);
        for v in polygon.iter() {
            cc::write_f32(buf, v);
        }
        cc::write_str(buf, region.from_id().as_bytes());
        cc::write_str(buf, region.to_id().as_bytes());
    }
    let children = svg.children();
    cc::write_i32(buf, children.len() as i32);
    for child in children.iter() {
        write_static_svg_element(buf, child);
    }
}

/// Encodes the `PluginResult` a Swift `ClientPluginResult` describes, from the
/// cursor `ClientPluginResult.cursorBytes()` writes (the same layout Kotlin's
/// `nativeEncodePluginResult` takes). Empty when the cursor is malformed.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_plugin_result_from_cursor(cursor: Vec<u8>) -> Vec<u8> {
    cc::encode_plugin_result_from_cursor(&cursor).unwrap_or_default()
}

/// Every read a CEL binding performs, as the Swift renderer's dependency
/// tracking needs it. See `aether_expr_reads`.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExprReads {
    /// The bound key when the whole expression is a bare read: an identifier's
    /// name, or a select chain rooted in one spelled as a dotted path.
    pub state_key: Option<String>,
    /// The value when the whole expression is a string constant.
    pub string_constant: Option<String>,
    /// Bare identifiers read anywhere in the expression, in visit order.
    pub idents: Vec<String>,
    /// The root identifier of each select chain rooted in one, in visit order.
    pub select_roots: Vec<String>,
    /// The flat dotted path of each such chain, parallel to `select_roots`.
    pub select_paths: Vec<String>,
    /// Every function called, in visit order.
    pub calls: Vec<String>,
}

/// Walks the CEL AST in `bytes` the way `ast_evaluator.rs` evaluates it and
/// reports what it reads. `None` when `bytes` is not an `Expr`.
///
/// A select chain that bottoms out in an identifier contributes its root and
/// its flat path (`a.b.c`), because the store may hold either; any other select
/// is walked through its operand. Calls, lists, structs (including computed map
/// keys) and comprehensions are walked recursively. Comprehension loop
/// variables are not filtered out; at worst that registers one spurious key.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_expr_reads(bytes: Vec<u8>) -> Option<ExprReads> {
    let expr = <ProtoExpr as Parse>::parse(&bytes).ok()?;
    let view = expr.as_view();
    let mut reads = ExprReads::default();
    match view.expr_kind() {
        ExprKindOneof::IdentExpr(ident) => {
            reads.state_key = Some(lossy(ident.name().as_bytes()));
        }
        ExprKindOneof::SelectExpr(_) => {
            reads.state_key = select_path(view).map(|(_, path)| path);
        }
        ExprKindOneof::ConstExpr(c) => {
            if let crate::ConstantKindOneof::StringValue(s) = c.constant_kind() {
                reads.string_constant = Some(lossy(s.as_bytes()));
            }
        }
        _ => {}
    }
    walk_reads(view, &mut reads);
    Some(reads)
}

/// `(root, "root.f1.f2")` when `expr` is a select chain rooted in an
/// identifier.
fn select_path(expr: ProtoExprView<'_>) -> Option<(String, String)> {
    let mut fields: Vec<String> = Vec::new();
    let mut current = expr;
    loop {
        match current.expr_kind() {
            ExprKindOneof::SelectExpr(sel) => {
                fields.push(lossy(sel.field().as_bytes()));
                if !sel.has_operand() {
                    return None;
                }
                current = sel.operand();
            }
            ExprKindOneof::IdentExpr(ident) => {
                if fields.is_empty() {
                    return None;
                }
                let root = lossy(ident.name().as_bytes());
                fields.reverse();
                let path = format!("{}.{}", root, fields.join("."));
                return Some((root, path));
            }
            _ => return None,
        }
    }
}

fn walk_reads(expr: ProtoExprView<'_>, reads: &mut ExprReads) {
    match expr.expr_kind() {
        ExprKindOneof::IdentExpr(ident) => {
            let name = lossy(ident.name().as_bytes());
            if !name.is_empty() {
                reads.idents.push(name);
            }
        }
        ExprKindOneof::SelectExpr(sel) => {
            if let Some((root, path)) = select_path(expr) {
                reads.select_roots.push(root);
                reads.select_paths.push(path);
            } else if sel.has_operand() {
                walk_reads(sel.operand(), reads);
            }
        }
        ExprKindOneof::CallExpr(call) => {
            reads.calls.push(lossy(call.function().as_bytes()));
            if call.has_target() {
                walk_reads(call.target(), reads);
            }
            for arg in call.args().iter() {
                walk_reads(arg, reads);
            }
        }
        ExprKindOneof::ListExpr(list) => {
            for element in list.elements().iter() {
                walk_reads(element, reads);
            }
        }
        ExprKindOneof::StructExpr(object) => {
            for entry in object.entries().iter() {
                if entry.has_map_key() {
                    walk_reads(entry.map_key(), reads);
                }
                if entry.has_value() {
                    walk_reads(entry.value(), reads);
                }
            }
        }
        ExprKindOneof::ComprehensionExpr(comp) => {
            if comp.has_iter_range() {
                walk_reads(comp.iter_range(), reads);
            }
            if comp.has_accu_init() {
                walk_reads(comp.accu_init(), reads);
            }
            if comp.has_loop_condition() {
                walk_reads(comp.loop_condition(), reads);
            }
            if comp.has_loop_step() {
                walk_reads(comp.loop_step(), reads);
            }
            if comp.has_result() {
                walk_reads(comp.result(), reads);
            }
        }
        _ => {}
    }
}

/// `token_hash` of a serialized `DesignTokens`, or `None` when `bytes` is not
/// one. Lets the Swift `TokenResolver` key its loaded-bundle set without
/// decoding the bundle itself.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_design_tokens_hash(bytes: Vec<u8>) -> Option<String> {
    let bundle = <lp::DesignTokens as Parse>::parse(&bytes).ok()?;
    Some(lossy(bundle.token_hash().as_bytes()))
}

/// `styles_hash` of a serialized `StyleTable`, or `None` when `bytes` is not
/// one. The style counterpart of `aether_design_tokens_hash`.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_style_table_hash(bytes: Vec<u8>) -> Option<String> {
    let table = <lp::StyleTable as Parse>::parse(&bytes).ok()?;
    Some(lossy(table.styles_hash().as_bytes()))
}

/// The serialized `LayoutResponse` a `<Route>` registers with the router:
/// `lfh` and `visual_tree.screen_id` are both `route_<path>`, and the screen's
/// root is the route's subtree. A `node_bytes` that does not parse yields an
/// empty root, as the Swift code it replaces did.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_route_layout_bytes(path: String, title: String, node_bytes: Vec<u8>) -> Vec<u8> {
    let node = <lp::UINode as Parse>::parse(&node_bytes).unwrap_or_else(|_| lp::UINode::new());
    let screen_id = format!("route_{}", path);
    let mut screen = lp::UIScreen::new();
    screen.set_screen_id(screen_id.as_str());
    screen.set_title(title.as_str());
    screen.set_root(node);
    let Ok(screen_bytes) = screen.serialize() else {
        return Vec::new();
    };
    let mut envelope = lp::LayoutResponse::new();
    envelope.set_lfh(screen_id.as_str());
    envelope.set_visual_tree(screen_bytes.as_slice());
    envelope.serialize().map(to_vec).unwrap_or_default()
}

/// The body of `POST /_aether/api/dev/logs`: a `ClientLogBatch` of one entry.
/// `stack` is left unset, not empty, when `None`.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_client_log_batch(
    level: String,
    tag: String,
    source: String,
    message: String,
    stack: Option<String>,
) -> Vec<u8> {
    let mut entry = lp::ClientLogEntry::new();
    entry.set_level(level.as_str());
    entry.set_tag(tag.as_str());
    entry.set_source(source.as_str());
    entry.set_message(message.as_str());
    if let Some(stack) = stack {
        entry.set_stack(stack.as_str());
    }
    let mut batch = lp::ClientLogBatch::new();
    batch.entries_mut().push(entry);
    batch.serialize().map(to_vec).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expr_rust_proto::expr::{
        create_struct::Entry as StructEntry, Call, Comprehension, CreateList, CreateStruct, Ident,
        Select,
    };

    fn ident(name: &str) -> ProtoExpr {
        let mut id = Ident::new();
        id.set_name(name);
        let mut e = ProtoExpr::new();
        e.set_ident_expr(id);
        e
    }

    fn select(operand: ProtoExpr, field: &str) -> ProtoExpr {
        let mut sel = Select::new();
        sel.set_operand(operand);
        sel.set_field(field);
        let mut e = ProtoExpr::new();
        e.set_select_expr(sel);
        e
    }

    fn call(function: &str, args: Vec<ProtoExpr>) -> ProtoExpr {
        let mut c = Call::new();
        c.set_function(function);
        for a in args {
            c.args_mut().push(a);
        }
        let mut e = ProtoExpr::new();
        e.set_call_expr(c);
        e
    }

    fn bytes_of(e: &ProtoExpr) -> Vec<u8> {
        e.serialize().map(to_vec).unwrap()
    }

    #[test]
    fn expr_reads_reports_a_bare_identifier_as_the_state_key() {
        let reads = aether_expr_reads(bytes_of(&ident("count"))).unwrap();
        assert_eq!(reads.state_key.as_deref(), Some("count"));
        assert_eq!(reads.idents, vec!["count".to_string()]);
        assert!(reads.select_roots.is_empty());
    }

    #[test]
    fn expr_reads_flattens_a_select_chain_rooted_in_an_identifier() {
        let e = select(select(ident("user"), "profile"), "name");
        let reads = aether_expr_reads(bytes_of(&e)).unwrap();
        assert_eq!(reads.state_key.as_deref(), Some("user.profile.name"));
        assert_eq!(reads.select_roots, vec!["user".to_string()]);
        assert_eq!(reads.select_paths, vec!["user.profile.name".to_string()]);
        assert!(reads.idents.is_empty());
    }

    #[test]
    fn expr_reads_leaves_the_state_key_unset_for_a_select_not_rooted_in_an_identifier() {
        // `f(x).field`: the chain bottoms out in a call, so there is no state path to watch
        // as a whole, but the call's own reads are still reported.
        let e = select(call("f", vec![ident("x")]), "field");
        let reads = aether_expr_reads(bytes_of(&e)).unwrap();
        assert_eq!(reads.state_key, None);
        assert!(reads.select_roots.is_empty());
        assert!(reads.select_paths.is_empty());
        assert_eq!(reads.idents, vec!["x".to_string()]);
        assert_eq!(reads.calls, vec!["f".to_string()]);
    }

    #[test]
    fn expr_reads_walks_lists_structs_and_comprehensions() {
        let mut list = CreateList::new();
        list.elements_mut().push(ident("a"));
        let mut list_expr = ProtoExpr::new();
        list_expr.set_list_expr(list);

        let mut entry = StructEntry::new();
        entry.set_map_key(ident("k"));
        entry.set_value(select(ident("obj"), "v"));
        let mut object = CreateStruct::new();
        object.entries_mut().push(entry);
        let mut struct_expr = ProtoExpr::new();
        struct_expr.set_struct_expr(object);

        let mut comp = Comprehension::new();
        comp.set_iter_range(ident("items"));
        comp.set_loop_step(call("now", vec![]));
        let mut comp_expr = ProtoExpr::new();
        comp_expr.set_comprehension_expr(comp);

        let e = call("f", vec![list_expr, struct_expr, comp_expr]);
        let reads = aether_expr_reads(bytes_of(&e)).unwrap();
        assert_eq!(reads.state_key, None);
        assert_eq!(reads.idents, vec!["a".to_string(), "k".to_string(), "items".to_string()]);
        assert_eq!(reads.select_roots, vec!["obj".to_string()]);
        assert_eq!(reads.select_paths, vec!["obj.v".to_string()]);
        assert_eq!(reads.calls, vec!["f".to_string(), "now".to_string()]);
    }

    #[test]
    fn expr_reads_rejects_bytes_that_are_not_an_expr() {
        assert_eq!(aether_expr_reads(vec![0xFF, 0xFF, 0xFF]), None);
    }

    #[test]
    fn proto_to_cursor_matches_the_shared_command_writer() {
        let mut params = lp::SetStateParams::new();
        params.set_key("k");
        let mut cmd = lp::Command::new();
        cmd.set_set_state_params(params);
        let bytes = cmd.serialize().map(to_vec).unwrap();
        let mut expected = Vec::new();
        cc::write_command(&mut expected, cmd.as_view());
        assert_eq!(aether_proto_to_cursor(ProtoCursorKind::Command, bytes), Some(expected));
        assert_eq!(aether_proto_to_cursor(ProtoCursorKind::Command, vec![0xFF, 0xFF]), None);
    }

    #[test]
    fn svg_scene_flags_attributes_the_static_renderer_cannot_draw() {
        let mut plain = lp::SvgElement::new();
        plain.set_type(lp::SvgElementType::Rect);
        let mut dashed = plain.clone();
        dashed.set_stroke_linecap(lp::SvgStrokeLinecap::Round);
        for (svg, flag) in [(plain, 0u8), (dashed, 1u8)] {
            let mut node = lp::UINode::new();
            node.set_svg_element(svg);
            let bytes = node.serialize().map(to_vec).unwrap();
            let cursor = aether_proto_to_cursor(ProtoCursorKind::SvgScene, bytes).unwrap();
            // has_svg, type (i32), empty view_box (i32 len), empty preserve_aspect_ratio (i32 len),
            // animate, needs_ae2d.
            assert_eq!(cursor[0], 1);
            assert_eq!(&cursor[1..5], &3i32.to_le_bytes());
            assert_eq!(&cursor[5..9], &0i32.to_le_bytes());
            assert_eq!(&cursor[9..13], &0i32.to_le_bytes());
            assert_eq!(cursor[13], 0);
            assert_eq!(cursor[14], flag);
        }
    }

    #[test]
    fn svg_scene_serializes_preserve_aspect_ratio_and_hit_regions() {
        let mut reg = lp::SvgHitRegion::new();
        reg.set_id("node_a");
        reg.set_kind("node");
        reg.set_label("Start");
        reg.set_x(12.5);
        reg.set_y(24.0);
        reg.set_width(80.0);
        reg.set_height(40.0);
        reg.set_callback("openStart");
        reg.set_tooltip("Begin flow");
        reg.set_from_id("FromNode");
        reg.set_to_id("ToNode");

        let mut svg = lp::SvgElement::new();
        svg.set_type(lp::SvgElementType::Svg);
        svg.set_view_box("0 0 200 100");
        svg.set_preserve_aspect_ratio("xMaxYMax meet");
        svg.hit_regions_mut().push(reg);

        let mut node = lp::UINode::new();
        node.set_svg_element(svg.clone());
        let bytes = node.serialize().map(to_vec).unwrap();
        let cursor = aether_proto_to_cursor(ProtoCursorKind::SvgScene, bytes).unwrap();
        assert_eq!(cursor[0], 1);
        let cursor_str = String::from_utf8_lossy(&cursor);
        assert!(cursor_str.contains("0 0 200 100"));
        assert!(cursor_str.contains("xMaxYMax meet"));
        assert!(cursor_str.contains("node_a"));
        assert!(cursor_str.contains("openStart"));
        assert!(cursor_str.contains("Begin flow"));
        assert!(cursor_str.contains("FromNode") && cursor_str.contains("ToNode"));

        let mut android_cursor = Vec::new();
        cc::write_svg_element(&mut android_cursor, svg.as_view());
        let android_str = String::from_utf8_lossy(&android_cursor);
        assert!(android_str.contains("0 0 200 100"));
        assert!(android_str.contains("xMaxYMax meet"));
        assert!(android_str.contains("node_a"));
        assert!(android_str.contains("openStart"));
        assert!(android_str.contains("Begin flow"));
        assert!(android_str.contains("FromNode") && android_str.contains("ToNode"));
    }

    #[test]
    fn route_layout_wraps_the_subtree_in_a_route_screen() {
        let mut node = lp::UINode::new();
        node.set_id("about-root");
        let node_bytes = node.serialize().map(to_vec).unwrap();
        let bytes = aether_route_layout_bytes("about".into(), "About".into(), node_bytes);
        let envelope = <lp::LayoutResponse as Parse>::parse(&bytes).unwrap();
        assert_eq!(envelope.lfh().to_str().unwrap(), "route_about");
        let screen = <lp::UIScreen as Parse>::parse(envelope.visual_tree()).unwrap();
        assert_eq!(screen.screen_id().to_str().unwrap(), "route_about");
        assert_eq!(screen.title().to_str().unwrap(), "About");
        assert_eq!(screen.root().id().to_str().unwrap(), "about-root");
    }

    #[test]
    fn client_log_batch_carries_one_entry_and_leaves_a_missing_stack_unset() {
        let bytes = aether_client_log_batch(
            "WARN".into(),
            "Tag".into(),
            "ios:client".into(),
            "msg".into(),
            None,
        );
        let batch = <lp::ClientLogBatch as Parse>::parse(&bytes).unwrap();
        assert_eq!(batch.entries().len(), 1);
        let entry = batch.entries().get(0).unwrap();
        assert_eq!(entry.level().to_str().unwrap(), "WARN");
        assert_eq!(entry.source().to_str().unwrap(), "ios:client");
        assert!(!entry.has_stack());
    }

    #[test]
    fn hashes_read_the_envelope_field_and_reject_garbage() {
        let mut tokens = lp::DesignTokens::new();
        tokens.set_token_hash("tok");
        let mut table = lp::StyleTable::new();
        table.set_styles_hash("sty");
        assert_eq!(
            aether_design_tokens_hash(tokens.serialize().map(to_vec).unwrap()).as_deref(),
            Some("tok")
        );
        assert_eq!(
            aether_style_table_hash(table.serialize().map(to_vec).unwrap()).as_deref(),
            Some("sty")
        );
        assert_eq!(aether_design_tokens_hash(vec![0xFF, 0xFF]), None);
    }

    #[test]
    fn plugin_result_round_trips_an_error_cursor() {
        let mut cursor = Vec::new();
        cc::write_str(&mut cursor, b"cb-1");
        cc::write_byte(&mut cursor, 2);
        cc::write_str(&mut cursor, b"boom");
        let bytes = aether_plugin_result_from_cursor(cursor);
        let res = <lp::PluginResult as Parse>::parse(&bytes).unwrap();
        assert_eq!(res.callback_id().to_str().unwrap(), "cb-1");
        assert_eq!(res.error().to_str().unwrap(), "boom");
    }

    #[test]
    fn plugin_result_round_trips_host_invoke_cursor() {
        let mut cursor = Vec::new();
        cc::write_str(&mut cursor, b"host_1");
        cc::write_byte(&mut cursor, 11);
        cc::write_str(&mut cursor, br#"{"ok":true}"#);
        cc::write_byte(&mut cursor, 1);
        let bytes = aether_plugin_result_from_cursor(cursor);
        let res = <lp::PluginResult as Parse>::parse(&bytes).unwrap();
        assert_eq!(res.callback_id().to_str().unwrap(), "host_1");
        assert_eq!(res.host_invoke().result_json().to_str().unwrap(), r#"{"ok":true}"#);
        assert!(res.host_invoke().handled());

        let mut unhandled = Vec::new();
        cc::write_str(&mut unhandled, b"host_2");
        cc::write_byte(&mut unhandled, 11);
        cc::write_str(&mut unhandled, b"");
        cc::write_byte(&mut unhandled, 0);
        let bytes = aether_plugin_result_from_cursor(unhandled);
        let res = <lp::PluginResult as Parse>::parse(&bytes).unwrap();
        assert_eq!(res.callback_id().to_str().unwrap(), "host_2");
        assert_eq!(res.host_invoke().result_json().to_str().unwrap(), "");
        assert!(!res.host_invoke().handled());
    }

    #[test]
    fn plugin_result_round_trips_http_headers_cursor() {
        let mut cursor = Vec::new();
        cc::write_str(&mut cursor, b"fetch_1");
        cc::write_byte(&mut cursor, 4);
        cc::write_i32(&mut cursor, 200);
        cc::write_str(&mut cursor, b"ok");
        cc::write_i32(&mut cursor, 2);
        cc::write_str(&mut cursor, b"content-type");
        cc::write_str(&mut cursor, b"application/json");
        cc::write_str(&mut cursor, b"etag");
        cc::write_str(&mut cursor, b"\"v1\"");
        let bytes = aether_plugin_result_from_cursor(cursor);
        let res = <lp::PluginResult as Parse>::parse(&bytes).unwrap();
        assert_eq!(res.http().status(), 200);
        assert_eq!(res.http().body().to_str().unwrap(), "ok");
        assert_eq!(
            res.http().headers().get("content-type").and_then(|v| v.to_str().ok()),
            Some("application/json")
        );
        assert_eq!(res.http().headers().get("etag").and_then(|v| v.to_str().ok()), Some("\"v1\""));

        // Oversized header count turns into an explicit PluginResult error.
        let mut too_many = Vec::new();
        cc::write_str(&mut too_many, b"fetch_2");
        cc::write_byte(&mut too_many, 4);
        cc::write_i32(&mut too_many, 200);
        cc::write_str(&mut too_many, b"ok");
        cc::write_i32(&mut too_many, (crate::constants::SECURITY_MAX_FETCH_RESPONSE_HEADERS + 1) as i32);
        let bytes = aether_plugin_result_from_cursor(too_many);
        let res = <lp::PluginResult as Parse>::parse(&bytes).unwrap();
        assert!(res.has_error());
        assert!(res.error().to_str().unwrap().contains("Response headers exceed"));

        // Oversized header byte size turns into an explicit PluginResult error.
        let mut too_big = Vec::new();
        cc::write_str(&mut too_big, b"fetch_3");
        cc::write_byte(&mut too_big, 4);
        cc::write_i32(&mut too_big, 200);
        cc::write_str(&mut too_big, b"ok");
        cc::write_i32(&mut too_big, 1);
        cc::write_str(&mut too_big, b"x-big");
        let huge = vec![b'a'; crate::constants::SECURITY_MAX_FETCH_RESPONSE_HEADER_BYTES];
        cc::write_str(&mut too_big, &huge);
        let bytes = aether_plugin_result_from_cursor(too_big);
        let res = <lp::PluginResult as Parse>::parse(&bytes).unwrap();
        assert!(res.has_error());
        assert!(res.error().to_str().unwrap().contains("Response headers exceed"));
    }
}

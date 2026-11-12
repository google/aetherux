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

//! Unit tests for `Canvas2DEncoder` and SVG/SMIL compilation.

use super::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_header_and_basic_opcodes() {
        let mut enc = Canvas2DEncoder::new();
        enc.save();
        enc.set_fill_color(0xFF33_6699);
        enc.fill_rect(10.0, 20.0, 100.0, 50.0);
        enc.restore();
        let bytes = enc.finish();

        assert_eq!(&bytes[0..4], b"AE2D");
        assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), 1);
        assert_eq!(u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]), 4);
        assert_eq!(bytes[12], OP_SAVE);
        assert_eq!(bytes[13], OP_SET_FILL_COLOR);
        assert_eq!(bytes[18], OP_FILL_RECT);
        assert_eq!(bytes[35], OP_RESTORE);
    }

    #[test]
    fn parses_css_colors_accurately() {
        assert_eq!(parse_css_color_argb("#f0a"), Some(0xFFFF_00AA));
        assert_eq!(parse_css_color_argb("#123456"), Some(0xFF12_3456));
        assert_eq!(parse_css_color_argb("#12345680"), Some(0x8012_3456));
        assert_eq!(parse_css_color_argb("rgb(255, 128, 0)"), Some(0xFFFF_8000));
        assert_eq!(parse_css_color_argb("rgba(0, 255, 128, 0.5)"), Some(0x8000_FF80));
        assert_eq!(parse_css_color_argb("none"), None);
    }

    #[test]
    fn parses_svg_path_with_arcs_and_smooth_curves() {
        let mut enc = Canvas2DEncoder::new();
        enc.begin_path();
        enc.emit_svg_path("M 10 10 L 50 10 A 20 20 0 0 1 70 30 Q 70 50 50 50 T 10 50 Z");
        enc.fill(false);
        assert!(enc.command_count() >= 7);
        assert!(!enc.is_capped());
    }

    #[test]
    fn enforces_max_command_guardrail() {
        let mut enc = Canvas2DEncoder::new();
        for _ in 0..(SECURITY_CANVAS_MAX_COMMANDS + 100) {
            enc.translate(1.0, 0.0);
        }
        assert_eq!(enc.command_count(), SECURITY_CANVAS_MAX_COMMANDS);
        assert!(enc.is_capped());
        let bytes = enc.finish();
        assert_eq!(
            u16::from_le_bytes([bytes[6], bytes[7]]),
            AE2D_FLAG_FRAME_TRUNCATED,
            "a capped frame is flagged as truncated"
        );
    }

    // --- Test helpers -------------------------------------------------------

    use crate::layout_rust_proto::SvgElement;
    use crate::{ProtoConstant, ProtoExpr};

    /// Splits an `AE2D` buffer into `(opcode, payload)` pairs.
    fn decode(bytes: &[u8]) -> Vec<(u8, Vec<u8>)> {
        let mut out = Vec::new();
        let mut i = AE2D_HEADER_BYTES;
        while i < bytes.len() {
            let op = bytes[i];
            i += 1;
            let len = match op {
                OP_SAVE | OP_RESTORE | OP_BEGIN_PATH | OP_CLOSE_PATH | OP_STROKE => 0,
                OP_SET_BLEND_MODE | OP_FILL | OP_CLIP => 1,
                OP_ROTATE | OP_SET_GLOBAL_ALPHA | OP_SET_FILL_COLOR | OP_SET_STROKE_COLOR => 4,
                OP_TRANSLATE | OP_SCALE | OP_MOVE_TO | OP_LINE_TO => 8,
                OP_SET_LINE_STYLE => 10,
                OP_QUAD_TO | OP_SET_SHADOW | OP_CLEAR_RECT | OP_FILL_RECT | OP_STROKE_RECT => 16,
                OP_ARC => 21,
                OP_TRANSFORM | OP_CUBIC_TO | OP_FILL_ROUND_RECT => 24,
                OP_SET_FILL_LINEAR_GRADIENT => 17 + bytes[i + 16] as usize * 8,
                OP_SET_FILL_RADIAL_GRADIENT => 25 + bytes[i + 24] as usize * 8,
                OP_SET_LINE_DASH => 5 + bytes[i + 4] as usize * 4,
                OP_FILL_TEXT => 17 + u16::from_le_bytes([bytes[i + 15], bytes[i + 16]]) as usize,
                other => panic!("unknown opcode {other:#x}"),
            };
            out.push((op, bytes[i..i + len].to_vec()));
            i += len;
        }
        out
    }

    fn f32_at(payload: &[u8], idx: usize) -> f32 {
        f32::from_le_bytes(payload[idx * 4..idx * 4 + 4].try_into().unwrap())
    }

    fn payloads(bytes: &[u8], op: u8) -> Vec<Vec<u8>> {
        decode(bytes).into_iter().filter(|(o, _)| *o == op).map(|(_, p)| p).collect()
    }

    fn num(v: f64) -> ProtoExpr {
        let mut c = ProtoConstant::new();
        c.set_double_value(v);
        let mut e = ProtoExpr::new();
        e.set_const_expr(c);
        e
    }

    fn text(s: &str) -> ProtoExpr {
        let mut c = ProtoConstant::new();
        c.set_string_value(s.to_string());
        let mut e = ProtoExpr::new();
        e.set_const_expr(c);
        e
    }

    fn el(ty: SvgElementType) -> SvgElement {
        let mut e = SvgElement::new();
        e.set_type(ty);
        e
    }

    fn animate(attr: &str, values: &[&str], dur_ms: i32, repeat: f32) -> SvgElement {
        let mut a = el(SvgElementType::Animate);
        a.set_attribute_name(attr);
        for v in values {
            a.values_mut().push(*v);
        }
        a.set_dur_ms(dur_ms);
        a.set_repeat_count(repeat);
        a
    }

    fn frame_at(t_sec: f64) -> CelFrameContext {
        CelFrameContext {
            t: t_sec,
            dt: 0.0,
            pointer_x: 0.0,
            pointer_y: 0.0,
            pointer_down: false,
            pointer_vx: 0.0,
            pointer_vy: 0.0,
        }
    }

    fn compile(root: &SvgElement, t_sec: f64) -> Vec<u8> {
        let store = Arc::new(StateStore::new());
        let frame = frame_at(t_sec);
        compile_svg_to_ae2d(root.as_view(), &store, Some(&frame), 100.0, 100.0)
    }

    fn circle_with(anims: Vec<SvgElement>) -> SvgElement {
        let mut c = el(SvgElementType::Circle);
        c.set_cx(num(50.0));
        c.set_cy(num(50.0));
        c.set_r(num(12.0));
        for a in anims {
            c.children_mut().push(a);
        }
        let mut root = el(SvgElementType::Svg);
        root.children_mut().push(c);
        root
    }

    /// `(cx, r)` of the (single) circle drawn.
    fn circle_arc(bytes: &[u8]) -> (f32, f32) {
        let arcs = payloads(bytes, OP_ARC);
        assert_eq!(arcs.len(), 1, "{:?}", decode(bytes));
        (f32_at(&arcs[0], 0), f32_at(&arcs[0], 2))
    }

    // --- Encoder --------------------------------------------------------------

    #[test]
    fn color_parser_rejects_non_ascii_hex_without_panicking() {
        assert_eq!(parse_css_color_argb("#aé"), None);
        assert_eq!(parse_css_color_argb("#éé"), None);
        assert_eq!(parse_css_color_argb("#12345é"), None);
    }

    #[test]
    fn save_restore_are_balanced_and_depth_capped() {
        let mut enc = Canvas2DEncoder::new();
        enc.restore();
        assert_eq!(enc.command_count(), 0, "an unmatched restore is not emitted");
        for _ in 0..(SECURITY_CANVAS_MAX_SAVE_DEPTH + 6) {
            enc.save();
        }
        assert_eq!(enc.save_depth(), SECURITY_CANVAS_MAX_SAVE_DEPTH);
        for _ in 0..(SECURITY_CANVAS_MAX_SAVE_DEPTH + 10) {
            enc.restore();
        }
        assert_eq!(enc.save_depth(), 0);
        assert_eq!(enc.command_count() as usize, 2 * SECURITY_CANVAS_MAX_SAVE_DEPTH);
    }

    #[test]
    fn set_transform_emits_delta_from_current_transform() {
        let mut enc = Canvas2DEncoder::new();
        enc.translate(10.0, 0.0);
        enc.scale(2.0, 2.0);
        enc.set_transform(1.0, 0.0, 0.0, 1.0, 5.0, 5.0);
        enc.reset_transform();
        enc.transform(f32::NAN, 0.0, 0.0, 1.0, 0.0, 0.0);
        let bytes = enc.into_bytes();
        let xf = payloads(&bytes, OP_TRANSFORM);
        assert_eq!(xf.len(), 2, "NaN transform is ignored");
        // inv(T(10,0) S(2)) * T(5,5) = [0.5, 0, 0, 0.5, -2.5, 2.5].
        let delta: Vec<f32> = (0..6).map(|i| f32_at(&xf[0], i)).collect();
        assert_eq!(delta, vec![0.5, 0.0, 0.0, 0.5, -2.5, 2.5]);
        // inv(T(5,5)) = T(-5,-5).
        let reset: Vec<f32> = (0..6).map(|i| f32_at(&xf[1], i)).collect();
        assert_eq!(reset, vec![1.0, 0.0, 0.0, 1.0, -5.0, -5.0]);
    }

    #[test]
    fn line_dash_follows_canvas_rules() {
        let mut enc = Canvas2DEncoder::new();
        enc.set_line_dash(0.0, &[5.0]);
        enc.set_line_dash(0.0, &[-1.0, 2.0]);
        enc.set_line_dash(0.0, &[0.0, 0.0]);
        let bytes = enc.into_bytes();
        let dashes = payloads(&bytes, OP_SET_LINE_DASH);
        assert_eq!(dashes.len(), 2, "a list with a negative entry is ignored");
        assert_eq!(dashes[0][4], 2, "odd lists are repeated");
        assert_eq!(dashes[1][4], 0, "all-zero lists mean solid");
    }

    #[test]
    fn oversized_text_is_dropped_without_panicking() {
        let mut enc = Canvas2DEncoder::new();
        let huge = "é".repeat(40_000);
        enc.fill_text_styled(&huge, 0.0, 0.0, f32::NAN, 400, 0);
        enc.fill_text_styled("ok", f32::INFINITY, 0.0, 12.0, 400, 0);
        assert!(enc.is_capped() || enc.command_count() == 1);
        let bytes = enc.into_bytes();
        for payload in &payloads(&bytes, OP_FILL_TEXT) {
            let len = u16::from_le_bytes([payload[15], payload[16]]) as usize;
            assert!(std::str::from_utf8(&payload[17..17 + len]).is_ok());
            assert!(f32_at(payload, 2).is_finite());
        }
    }

    // --- SMIL -----------------------------------------------------------------

    #[test]
    fn smil_repeat_count_semantics() {
        // Absent repeatCount (0) plays once, then reverts to the base value.
        assert_eq!(
            circle_arc(&compile(
                &circle_with(vec![animate("r", &["8", "22", "8"], 1500, 0.0)]),
                0.75
            ))
            .1,
            22.0
        );
        assert_eq!(
            circle_arc(&compile(
                &circle_with(vec![animate("r", &["8", "22", "8"], 1500, 0.0)]),
                2.0
            ))
            .1,
            12.0
        );
        // `indefinite` (-1) keeps looping.
        assert_eq!(
            circle_arc(&compile(
                &circle_with(vec![animate("r", &["8", "22", "8"], 1500, -1.0)]),
                2.25
            ))
            .1,
            22.0
        );
        // freeze with a fractional count holds the fractional end state.
        let mut frozen = animate("r", &["0", "20"], 1000, 1.5);
        frozen.set_freeze_on_end(true);
        assert_eq!(circle_arc(&compile(&circle_with(vec![frozen]), 10.0)).1, 10.0);
    }

    #[test]
    fn smil_paced_discrete_and_additive() {
        let mut paced = animate("cx", &["0", "10", "30"], 1000, -1.0);
        paced.set_calc_mode(SvgCalcMode::Paced);
        // Halfway through a 30-unit path is 15 (linear would give 10).
        assert_eq!(circle_arc(&compile(&circle_with(vec![paced]), 0.5)).0, 15.0);

        let mut discrete = animate("cx", &["1", "2", "3"], 1000, -1.0);
        discrete.set_calc_mode(SvgCalcMode::Discrete);
        for kt in [0.0, 0.8, 1.0] {
            discrete.key_times_mut().push(kt);
        }
        assert_eq!(circle_arc(&compile(&circle_with(vec![discrete.clone()]), 0.5)).0, 1.0);
        assert_eq!(circle_arc(&compile(&circle_with(vec![discrete]), 0.9)).0, 2.0);

        let base = animate("cx", &["10", "10"], 1000, -1.0);
        let mut add = animate("cx", &["5", "5"], 1000, -1.0);
        add.set_additive_sum(true);
        assert_eq!(circle_arc(&compile(&circle_with(vec![base, add.clone()]), 0.5)).0, 15.0);
        // Additive alone adds to the attribute's own value (50).
        assert_eq!(circle_arc(&compile(&circle_with(vec![add]), 0.5)).0, 55.0);
    }

    #[test]
    fn smil_empty_endpoint_uses_the_attribute_base_value() {
        // `to`-only lowers to ["", to]: animate from the element's r (12).
        let to_only = animate("r", &["", "20"], 1000, -1.0);
        assert_eq!(circle_arc(&compile(&circle_with(vec![to_only]), 0.5)).1, 16.0);
        // `from`-only lowers to [from, ""]: animate back to cx (50).
        let from_only = animate("cx", &["30", ""], 1000, -1.0);
        assert_eq!(circle_arc(&compile(&circle_with(vec![from_only]), 0.5)).0, 40.0);
        // No base value to substitute: the animation is ignored.
        let no_base = animate("stroke-dashoffset", &["", "20"], 1000, -1.0);
        assert_eq!(circle_arc(&compile(&circle_with(vec![no_base]), 0.5)), (50.0, 12.0));
    }

    #[test]
    fn smil_animate_transform_replaces_and_expands_scale() {
        let mut rect = el(SvgElementType::Rect);
        rect.set_width(num(10.0));
        rect.set_height(num(10.0));
        rect.set_transform(text("translate(40, 0)"));
        let mut scale = el(SvgElementType::AnimateTransform);
        scale.set_transform_type(SvgTransformType::Scale);
        scale.values_mut().push("2");
        scale.values_mut().push("2");
        scale.set_dur_ms(1000);
        scale.set_repeat_count(-1.0);
        rect.children_mut().push(scale);
        let mut root = el(SvgElementType::Svg);
        root.children_mut().push(rect);
        let bytes = compile(&root, 0.5);
        assert!(payloads(&bytes, OP_TRANSLATE).is_empty(), "replace drops the static transform");
        let scales = payloads(&bytes, OP_SCALE);
        assert_eq!(scales.len(), 1);
        assert_eq!((f32_at(&scales[0], 0), f32_at(&scales[0], 1)), (2.0, 2.0));
    }

    #[test]
    fn nested_opacity_multiplies() {
        let mut rect = el(SvgElementType::Rect);
        rect.set_width(num(10.0));
        rect.set_height(num(10.0));
        rect.set_opacity(num(0.5));
        let mut g = el(SvgElementType::G);
        g.set_opacity(num(0.5));
        g.children_mut().push(rect);
        let mut root = el(SvgElementType::Svg);
        root.children_mut().push(g);
        let alphas: Vec<f32> = payloads(&compile(&root, 0.0), OP_SET_GLOBAL_ALPHA)
            .iter()
            .map(|p| f32_at(p, 0))
            .collect();
        assert_eq!(alphas, vec![0.5, 0.25]);
    }

    #[test]
    fn rect_radii_default_to_each_other_and_empty_rects_draw_nothing() {
        let mut rounded = el(SvgElementType::Rect);
        rounded.set_width(num(40.0));
        rounded.set_height(num(20.0));
        rounded.set_rx(num(30.0));
        let mut empty = el(SvgElementType::Rect);
        empty.set_width(num(0.0));
        empty.set_height(num(20.0));
        let mut root = el(SvgElementType::Svg);
        root.children_mut().push(rounded);
        root.children_mut().push(empty);
        let bytes = compile(&root, 0.0);
        let cubics = payloads(&bytes, OP_CUBIC_TO);
        assert_eq!(cubics.len(), 4, "one cubic per rounded corner");
        // rx clamps to w/2 = 20, ry (= rx = 30) clamps to h/2 = 10: the first
        // corner ends at (40, 10).
        assert_eq!((f32_at(&cubics[0], 4), f32_at(&cubics[0], 5)), (40.0, 10.0));
        assert_eq!(payloads(&bytes, OP_MOVE_TO).len(), 1, "the zero-width rect emits no path");
    }

    #[test]
    fn gradients_default_to_object_bounding_box_units() {
        let mut grad = el(SvgElementType::LinearGradient);
        grad.set_id("g");
        for (offset, color) in [("0%", "#ff0000"), ("100%", "#0000ff")] {
            let mut stop = el(SvgElementType::Stop);
            stop.set_offset(text(offset));
            stop.set_stop_color(text(color));
            grad.children_mut().push(stop);
        }
        let mut defs = el(SvgElementType::Defs);
        defs.children_mut().push(grad);
        let mut rect = el(SvgElementType::Rect);
        rect.set_x(num(10.0));
        rect.set_y(num(20.0));
        rect.set_width(num(100.0));
        rect.set_height(num(50.0));
        rect.set_fill(text("url(#g)"));
        let mut missing = rect.clone();
        missing.set_fill(text("url(#nope)"));
        let mut root = el(SvgElementType::Svg);
        root.children_mut().push(defs);
        root.children_mut().push(rect);
        root.children_mut().push(missing);
        let bytes = compile(&root, 0.0);
        let grads = payloads(&bytes, OP_SET_FILL_LINEAR_GRADIENT);
        assert_eq!(grads.len(), 1);
        let g = &grads[0];
        let endpoints: Vec<f32> = (0..4).map(|i| f32_at(g, i)).collect();
        assert_eq!(endpoints, vec![10.0, 20.0, 110.0, 20.0]);
        assert_eq!(g[16], 2);
        assert_eq!((f32_at(&g[17..], 0), f32_at(&g[25..], 0)), (0.0, 1.0), "percent offsets");
        assert_eq!(payloads(&bytes, OP_FILL).len(), 1, "a missing paint server renders as none");
    }

    fn two_stop_gradient(ty: SvgElementType, id: &str) -> SvgElement {
        let mut grad = el(ty);
        grad.set_id(id);
        for (offset, color) in [("0%", "#ff0000"), ("100%", "#0000ff")] {
            let mut stop = el(SvgElementType::Stop);
            stop.set_offset(text(offset));
            stop.set_stop_color(text(color));
            grad.children_mut().push(stop);
        }
        grad
    }

    #[test]
    fn gradient_transform_applies_before_the_bounding_box_mapping() {
        let mut grad = two_stop_gradient(SvgElementType::LinearGradient, "g");
        // Rotating the default horizontal axis (0,0)->(1,0) by 90deg makes it vertical.
        grad.set_gradient_transform("rotate(90)");
        let mut defs = el(SvgElementType::Defs);
        defs.children_mut().push(grad);
        let mut rect = el(SvgElementType::Rect);
        rect.set_x(num(10.0));
        rect.set_y(num(20.0));
        rect.set_width(num(100.0));
        rect.set_height(num(50.0));
        rect.set_fill(text("url(#g)"));
        let mut root = el(SvgElementType::Svg);
        root.children_mut().push(defs);
        root.children_mut().push(rect);
        let bytes = compile(&root, 0.0);
        let grads = payloads(&bytes, OP_SET_FILL_LINEAR_GRADIENT);
        assert_eq!(grads.len(), 1);
        let endpoints: Vec<f32> = (0..4).map(|i| f32_at(&grads[0], i).round()).collect();
        assert_eq!(endpoints, vec![10.0, 20.0, 10.0, 70.0]);
    }

    #[test]
    fn user_space_gradient_transform_scales_the_radial_radius() {
        let mut grad = two_stop_gradient(SvgElementType::RadialGradient, "r");
        grad.set_gradient_units("userSpaceOnUse");
        grad.set_cx(num(10.0));
        grad.set_cy(num(10.0));
        grad.set_r(num(5.0));
        grad.set_gradient_transform("translate(20 30) scale(2)");
        let mut defs = el(SvgElementType::Defs);
        defs.children_mut().push(grad);
        let mut rect = el(SvgElementType::Rect);
        rect.set_width(num(100.0));
        rect.set_height(num(100.0));
        rect.set_fill(text("url(#r)"));
        let mut root = el(SvgElementType::Svg);
        root.children_mut().push(defs);
        root.children_mut().push(rect);
        let bytes = compile(&root, 0.0);
        let grads = payloads(&bytes, OP_SET_FILL_RADIAL_GRADIENT);
        assert_eq!(grads.len(), 1);
        // cx' = 20 + 2 * 10, cy' = 30 + 2 * 10, r' = 2 * 5.
        let g = &grads[0];
        assert_eq!((f32_at(g, 0), f32_at(g, 1), f32_at(g, 5)), (40.0, 50.0, 10.0));
    }

    #[test]
    fn parse_svg_transform_matrix_composes_left_to_right() {
        assert_eq!(parse_svg_transform_matrix(""), None);
        assert_eq!(parse_svg_transform_matrix("bogus(1)"), None);
        let m = parse_svg_transform_matrix("translate(5, 6) scale(2 3)").unwrap();
        assert_eq!(apply_affine(Some(m), 1.0, 1.0), (7.0, 9.0));
        let skew = parse_svg_transform_matrix("skewX(45)").unwrap();
        let (x, y) = apply_affine(Some(skew), 0.0, 2.0);
        assert!((x - 2.0).abs() < 1e-5 && (y - 2.0).abs() < 1e-5);
    }

    #[test]
    fn mask_referencing_a_clip_path_clips_like_clip_path() {
        let mut clip_rect = el(SvgElementType::Rect);
        clip_rect.set_width(num(10.0));
        clip_rect.set_height(num(10.0));
        let mut clip = el(SvgElementType::ClipPath);
        clip.set_id("m");
        clip.children_mut().push(clip_rect);
        let mut defs = el(SvgElementType::Defs);
        defs.children_mut().push(clip);
        let mut masked = el(SvgElementType::Rect);
        masked.set_width(num(50.0));
        masked.set_height(num(50.0));
        masked.set_mask_ref("url(#m)");
        let mut unresolved = masked.clone();
        unresolved.set_mask_ref("url(#missing)");
        let mut root = el(SvgElementType::Svg);
        root.children_mut().push(defs);
        root.children_mut().push(masked);
        let bytes = compile(&root, 0.0);
        assert_eq!(payloads(&bytes, OP_CLIP).len(), 1, "{:?}", decode(&bytes));
        let mut root = el(SvgElementType::Svg);
        root.children_mut().push(unresolved);
        assert!(
            payloads(&compile(&root, 0.0), OP_CLIP).is_empty(),
            "an unresolved mask is ignored"
        );
    }

    #[test]
    fn hex_fill_and_stroke_are_colors_not_paint_server_refs() {
        // `#3b82f6` is a color; only `url(#id)` names a paint server.
        let mut circle = el(SvgElementType::Circle);
        circle.set_cx(num(50.0));
        circle.set_cy(num(50.0));
        circle.set_r(num(12.0));
        circle.set_fill(text("#3b82f6"));
        circle.set_stroke(text("#e2e8f0"));
        let mut root = el(SvgElementType::Svg);
        root.children_mut().push(circle);
        let bytes = compile(&root, 0.0);
        let fills = payloads(&bytes, OP_SET_FILL_COLOR);
        assert_eq!(fills.len(), 1, "{:?}", decode(&bytes));
        assert_eq!(
            u32::from_le_bytes([fills[0][0], fills[0][1], fills[0][2], fills[0][3]]),
            0xFF3B_82F6
        );
        assert_eq!(payloads(&bytes, OP_FILL).len(), 1);
        let strokes = payloads(&bytes, OP_SET_STROKE_COLOR);
        assert_eq!(strokes.len(), 1);
        assert_eq!(
            u32::from_le_bytes([strokes[0][0], strokes[0][1], strokes[0][2], strokes[0][3]]),
            0xFFE2_E8F0
        );
        assert_eq!(payloads(&bytes, OP_STROKE).len(), 1);
    }

    #[test]
    fn view_box_alignment_and_slice() {
        let place = |par: &str| -> (f32, f32, f32) {
            let mut enc = Canvas2DEncoder::new();
            apply_view_box_transform(&mut enc, 0.0, 0.0, 100.0, 100.0, 200.0, 100.0, par);
            let bytes = enc.into_bytes();
            let t = &payloads(&bytes, OP_TRANSLATE)[0];
            let s = &payloads(&bytes, OP_SCALE)[0];
            (f32_at(t, 0), f32_at(t, 1), f32_at(s, 0))
        };
        assert_eq!(place(""), (50.0, 0.0, 1.0));
        assert_eq!(place("xMinYMin meet"), (0.0, 0.0, 1.0));
        assert_eq!(place("xMaxYMax"), (100.0, 0.0, 1.0));
        assert_eq!(place("xMidYMin slice"), (0.0, 0.0, 2.0));
        assert_eq!(place("xMidYMax slice"), (0.0, -100.0, 2.0));
    }

    #[test]
    fn svg_animation_budget_is_enforced() {
        let anims: Vec<SvgElement> = (0..(SECURITY_SVG_MAX_ANIMATIONS + 10))
            .map(|i| {
                let mut a = animate("r", &["1", "1"], 1000, -1.0);
                if i == SECURITY_SVG_MAX_ANIMATIONS + 5 {
                    a = animate("r", &["99", "99"], 1000, -1.0);
                }
                a
            })
            .collect();
        assert_eq!(
            circle_arc(&compile(&circle_with(anims), 0.5)).1,
            1.0,
            "animations past the budget are skipped"
        );
    }

    // --- SVG presentation attribute inheritance ---------------------------------

    fn u32_payloads(bytes: &[u8], op: u8) -> Vec<u32> {
        payloads(bytes, op)
            .iter()
            .map(|p| u32::from_le_bytes(p[0..4].try_into().unwrap()))
            .collect()
    }

    fn rect_10() -> SvgElement {
        let mut r = el(SvgElementType::Rect);
        r.set_width(num(10.0));
        r.set_height(num(10.0));
        r
    }

    #[test]
    fn svg_group_fill_and_stroke_reach_child_shapes() {
        let mut g = el(SvgElementType::G);
        g.set_fill(text("#ff0000"));
        g.set_stroke(text("#00ff00"));
        g.set_stroke_width(num(3.0));
        g.set_stroke_linecap(SvgStrokeLinecap::Round);
        g.set_fill_rule("evenodd");
        g.children_mut().push(rect_10());
        let mut root = el(SvgElementType::Svg);
        root.children_mut().push(g);
        let bytes = compile(&root, 0.0);
        assert_eq!(u32_payloads(&bytes, OP_SET_FILL_COLOR), vec![0xFFFF_0000]);
        assert_eq!(u32_payloads(&bytes, OP_SET_STROKE_COLOR), vec![0xFF00_FF00]);
        let style = &payloads(&bytes, OP_SET_LINE_STYLE)[0];
        assert_eq!((f32_at(style, 0), style[4]), (3.0, 1), "width and round cap inherited");
        assert_eq!(payloads(&bytes, OP_FILL), vec![vec![1u8]], "fill-rule inherited");
    }

    #[test]
    fn svg_root_attributes_reach_shapes_and_own_values_win() {
        // `<svg fill="none" stroke="#0000ff">`: the icon idiom.
        let mut root = el(SvgElementType::Svg);
        root.set_fill(text("none"));
        root.set_stroke(text("#0000ff"));
        let mut own = rect_10();
        own.set_fill(text("#123456"));
        root.children_mut().push(rect_10());
        root.children_mut().push(own);
        let bytes = compile(&root, 0.0);
        assert_eq!(u32_payloads(&bytes, OP_SET_FILL_COLOR), vec![0xFF12_3456], "only the own fill");
        assert_eq!(payloads(&bytes, OP_FILL).len(), 1);
        assert_eq!(u32_payloads(&bytes, OP_SET_STROKE_COLOR), vec![0xFF00_00FF, 0xFF00_00FF]);
    }

    #[test]
    fn svg_inheritance_stops_at_the_nearest_setter_and_skips_opacity() {
        let mut inner = el(SvgElementType::G);
        inner.set_fill(text("inherit"));
        inner.set_fill_opacity(num(0.5));
        inner.children_mut().push(rect_10());
        let mut outer = el(SvgElementType::G);
        outer.set_fill(text("#ff0000"));
        outer.set_opacity(num(0.5));
        outer.children_mut().push(inner);
        let mut root = el(SvgElementType::Svg);
        root.children_mut().push(outer);
        let bytes = compile(&root, 0.0);
        // `inherit` keeps the outer red; fill-opacity 0.5 halves its alpha.
        assert_eq!(u32_payloads(&bytes, OP_SET_FILL_COLOR), vec![0x80FF_0000]);
        // Group opacity is applied once (as global alpha), not inherited again.
        let alphas: Vec<f32> =
            payloads(&bytes, OP_SET_GLOBAL_ALPHA).iter().map(|p| f32_at(p, 0)).collect();
        assert_eq!(alphas, vec![0.5]);
    }

    #[test]
    fn svg_text_inherits_font_size_weight_and_anchor() {
        let mut t = el(SvgElementType::Text);
        t.set_text_content(text("Hi"));
        let mut g = el(SvgElementType::G);
        g.set_font_size(num(20.0));
        g.set_font_weight("bold");
        g.set_text_anchor("middle");
        g.set_fill(text("#ff0000"));
        g.children_mut().push(t);
        let mut root = el(SvgElementType::Svg);
        root.children_mut().push(g);
        let bytes = compile(&root, 0.0);
        let draw = &payloads(&bytes, OP_FILL_TEXT)[0];
        assert_eq!(f32_at(draw, 2), 20.0);
        assert_eq!(u16::from_le_bytes([draw[12], draw[13]]), 700);
        assert_eq!(draw[14], 1, "text-anchor middle");
        assert_eq!(u32_payloads(&bytes, OP_SET_FILL_COLOR), vec![0xFFFF_0000]);
    }

    #[test]
    fn smil_path_d_and_points_morphing_with_topology_fallback() {
        let mut path = el(SvgElementType::Path);
        path.set_d(text("M 0 0 L 10 20"));
        path.set_stroke(text("#ffffff"));
        path.children_mut().push(animate(
            "d",
            &["M 0 0 L 10 20 C 10 20 30 40 50 60 Z", "M 10 10 L 30 40 C 30 40 50 60 70 80 Z"],
            1000,
            1.0,
        ));
        let mut root = el(SvgElementType::Svg);
        root.children_mut().push(path);
        let bytes = compile(&root, 0.5);
        let moves = payloads(&bytes, OP_MOVE_TO);
        let lines = payloads(&bytes, OP_LINE_TO);
        let cubics = payloads(&bytes, OP_CUBIC_TO);
        assert_eq!((f32_at(&moves[0], 0), f32_at(&moves[0], 1)), (5.0, 5.0));
        assert_eq!((f32_at(&lines[0], 0), f32_at(&lines[0], 1)), (20.0, 30.0));
        assert_eq!(
            (
                f32_at(&cubics[0], 0),
                f32_at(&cubics[0], 1),
                f32_at(&cubics[0], 2),
                f32_at(&cubics[0], 3),
                f32_at(&cubics[0], 4),
                f32_at(&cubics[0], 5),
            ),
            (20.0, 30.0, 40.0, 50.0, 60.0, 70.0)
        );

        // Incompatible path command topology falls back to discrete step at 50%.
        let mut mismatch_path = el(SvgElementType::Path);
        mismatch_path.set_stroke(text("#ffffff"));
        mismatch_path.children_mut().push(animate(
            "d",
            &["M 0 0 L 10 20", "M 0 0 C 1 2 3 4 5 6"],
            1000,
            1.0,
        ));
        let mut mismatch_root = el(SvgElementType::Svg);
        mismatch_root.children_mut().push(mismatch_path);
        assert_eq!(payloads(&compile(&mismatch_root, 0.25), OP_LINE_TO).len(), 1);
        assert_eq!(payloads(&compile(&mismatch_root, 0.75), OP_CUBIC_TO).len(), 1);

        // Polygon `points` morphing interpolates coordinate lists.
        let mut poly = el(SvgElementType::Polygon);
        poly.set_fill(text("#ff0000"));
        poly.children_mut().push(animate(
            "points",
            &["0,0 10,0 10,10", "0,0 30,0 30,30"],
            1000,
            1.0,
        ));
        let mut poly_root = el(SvgElementType::Svg);
        poly_root.children_mut().push(poly);
        let poly_lines = payloads(&compile(&poly_root, 0.5), OP_LINE_TO);
        assert_eq!((f32_at(&poly_lines[0], 0), f32_at(&poly_lines[0], 1)), (20.0, 0.0));
        assert_eq!((f32_at(&poly_lines[1], 0), f32_at(&poly_lines[1], 1)), (20.0, 20.0));
    }

    fn compile_ph(root: &SvgElement, t_sec: f64, ph: &mut SvgPlayback) -> Vec<u8> {
        let store = Arc::new(StateStore::new());
        let frame = frame_at(t_sec);
        compile_svg_with_playback_to_ae2d(
            root.as_view(),
            &[],
            &store,
            Some(&frame),
            100.0,
            100.0,
            Some(ph),
        )
    }

    #[test]
    fn svg_playback_integrates_speed_changes_and_counts_loops() {
        // r: 10 -> 30 over 1 s.
        let mut el = circle_with(vec![animate("r", &["10", "30"], 1000, 1.0)]);
        el.set_playback_speed(num(1.0));
        let mut ph = SvgPlayback::default();
        compile_ph(&el, 0.0, &mut ph);
        assert_eq!(circle_arc(&compile_ph(&el, 0.25, &mut ph)).1, 15.0);
        // Doubling the speed continues from 0.25 (a rescaled clock would jump
        // to 0.5 here).
        el.set_playback_speed(num(2.0));
        assert_eq!(circle_arc(&compile_ph(&el, 0.25, &mut ph)).1, 15.0);
        assert_eq!(circle_arc(&compile_ph(&el, 0.375, &mut ph)).1, 20.0);
        // Reversing plays back down from the current frame. (Each interval is
        // integrated at the speed in effect during it.)
        el.set_playback_speed(num(-1.0));
        assert_eq!(circle_arc(&compile_ph(&el, 0.375, &mut ph)).1, 20.0);
        assert_eq!(circle_arc(&compile_ph(&el, 0.625, &mut ph)).1, 15.0);
        // ...and completes at the start of the range.
        let done = compile_ph(&el, 2.0, &mut ph);
        assert_eq!(circle_arc(&done).1, 10.0);
        assert_eq!(decode_ae2d_animation_status(&done), Some((true, false, 0.0)));
        // A clock reset (client restarted at 0) moves nothing.
        el.set_playback_speed(num(1.0));
        compile_ph(&el, 0.0, &mut ph);
        assert_eq!(circle_arc(&compile_ph(&el, 0.25, &mut ph)).1, 15.0);

        // Looping: the header counts each pass (mod 16).
        let mut looping = circle_with(vec![animate("r", &["10", "30"], 1000, -1.0)]);
        looping.set_playback_speed(num(1.0));
        let mut lph = SvgPlayback::default();
        let first = compile_ph(&looping, 0.0, &mut lph);
        assert_eq!(decode_ae2d_loop_count(&first), Some(0));
        let mid = compile_ph(&looping, 0.5, &mut lph);
        assert_eq!(decode_ae2d_loop_count(&mid), Some(0));
        let wrapped = compile_ph(&looping, 1.25, &mut lph);
        assert_eq!(decode_ae2d_loop_count(&wrapped), Some(1));
        assert_eq!(circle_arc(&wrapped).1, 15.0);
        assert_eq!(decode_ae2d_loop_count(&compile_ph(&looping, 3.5, &mut lph)), Some(3));
        // Stopping resets the count and the position.
        looping.set_playback_state(text("stopped"));
        let stopped = compile_ph(&looping, 4.0, &mut lph);
        assert_eq!(decode_ae2d_loop_count(&stopped), Some(0));
        assert_eq!(circle_arc(&stopped).1, 10.0);
        looping.set_playback_state(text("playing"));
        assert_eq!(circle_arc(&compile_ph(&looping, 4.25, &mut lph)).1, 10.0);
        assert_eq!(circle_arc(&compile_ph(&looping, 4.5, &mut lph)).1, 15.0);

        // Playing after a scrub continues from the scrubbed frame.
        let mut scrub = circle_with(vec![animate("r", &["10", "30"], 1000, 1.0)]);
        scrub.set_progress(num(0.5));
        let mut sph = SvgPlayback::default();
        compile_ph(&scrub, 0.0, &mut sph);
        scrub.clear_progress();
        scrub.set_playback_speed(num(1.0));
        assert_eq!(circle_arc(&compile_ph(&scrub, 0.25, &mut sph)).1, 20.0);
        assert_eq!(circle_arc(&compile_ph(&scrub, 0.5, &mut sph)).1, 25.0);
    }

    #[test]
    fn svg_root_scrubbing_subrange_reverse_and_playback_state() {
        let store = Arc::new(StateStore::default());

        // Explicit `progress` scrubs deterministically and pauses active clock playback.
        let mut scrubbed = circle_with(vec![animate("r", &["10", "30"], 2000, 1.0)]);
        scrubbed.set_progress(num(0.25));
        assert!(!svg_root_is_actively_playing(scrubbed.as_view(), &store));
        let scrubbed_bytes = compile(&scrubbed, 99.0);
        assert_eq!(circle_arc(&scrubbed_bytes).1, 15.0);
        let (completed, playing, prog) = decode_ae2d_animation_status(&scrubbed_bytes).unwrap();
        assert!(!completed);
        assert!(!playing);
        assert!((prog - 0.25).abs() < 1e-4);

        // Sub-range `[progress_start, progress_end]` remaps scrubbed progress.
        let mut ranged = circle_with(vec![animate("r", &["10", "30"], 2000, 1.0)]);
        ranged.set_progress_start(num(0.25));
        ranged.set_progress_end(num(0.75));
        ranged.set_progress(num(0.5));
        assert_eq!(circle_arc(&compile(&ranged, 0.0)).1, 20.0);

        // Reverse playback (`playback_speed < 0`) plays from end to start and signals completion.
        let mut reversed = circle_with(vec![animate("r", &["10", "30"], 1000, 1.0)]);
        reversed.set_playback_speed(num(-1.0));
        assert!(svg_root_is_actively_playing(reversed.as_view(), &store));
        let rev_mid = compile(&reversed, 0.25);
        assert_eq!(circle_arc(&rev_mid).1, 25.0);
        assert_eq!(decode_ae2d_animation_status(&rev_mid), Some((false, true, 0.75)));
        let rev_done = compile(&reversed, 1.5);
        assert_eq!(circle_arc(&rev_done).1, 10.0);
        assert_eq!(decode_ae2d_animation_status(&rev_done), Some((true, false, 0.0)));

        // `playback_state = "paused"` halts active playback and freezes the
        // position the (frozen) client clock reached, rather than rewinding.
        let mut paused = circle_with(vec![animate("r", &["10", "30"], 1000, -1.0)]);
        paused.set_progress_start(num(0.5));
        paused.set_playback_state(text("paused"));
        assert!(!svg_root_is_actively_playing(paused.as_view(), &store));
        // Clock frozen at 0.25 s: phase 0.5 of the 500 ms range [0.5, 1].
        let paused_bytes = compile(&paused, 0.25);
        assert_eq!(circle_arc(&paused_bytes).1, 25.0);
        assert_eq!(decode_ae2d_animation_status(&paused_bytes), Some((false, false, 0.75)));
        assert_eq!(paused_bytes[6] as u16 & AE2D_FLAG_ANIMATION_STOPPED, 0);

        // `"stopped"` rests at the start of the active range and asks clients
        // to reset their clock.
        let mut stopped = circle_with(vec![animate("r", &["10", "30"], 1000, -1.0)]);
        stopped.set_progress_start(num(0.5));
        stopped.set_playback_state(text("stopped"));
        assert!(!svg_root_is_actively_playing(stopped.as_view(), &store));
        let stopped_bytes = compile(&stopped, 3.0);
        assert_eq!(circle_arc(&stopped_bytes).1, 20.0);
        assert_ne!(stopped_bytes[6] as u16 & AE2D_FLAG_ANIMATION_STOPPED, 0);

        // The enum spellings and `0` (`PLAYBACK_STATE_UNKNOWN`) are accepted.
        for (value, playing) in [
            (text("PLAYBACK_STATE_PLAYING"), true),
            (text("PLAYBACK_STATE_PAUSED"), false),
            (text("PLAYBACK_STATE_STOPPED"), false),
            (text("PLAYBACK_STATE_UNKNOWN"), false),
            (num(0.0), false),
            (num(1.0), true),
        ] {
            let mut el = circle_with(vec![animate("r", &["10", "30"], 1000, -1.0)]);
            el.set_playback_state(value);
            assert_eq!(svg_root_is_actively_playing(el.as_view(), &store), playing);
        }
    }

    #[test]
    fn svg_text_inherits_font_family() {
        let mut grad = el(SvgElementType::LinearGradient);
        grad.set_id("g");
        for (offset, color) in [("0%", "#ff0000"), ("100%", "#0000ff")] {
            let mut stop = el(SvgElementType::Stop);
            stop.set_offset(text(offset));
            stop.set_stop_color(text(color));
            grad.children_mut().push(stop);
        }
        let mut defs = el(SvgElementType::Defs);
        defs.children_mut().push(grad);

        let mut t = el(SvgElementType::Text);
        t.set_x(num(10.0));
        t.set_y(num(20.0));
        t.set_fill(text("url(#g)"));
        t.set_text_content(text("Hello"));

        let mut g = el(SvgElementType::G);
        g.set_font_family("monospace");
        g.set_font_size(num(10.0));
        g.children_mut().push(t);

        let mut root = el(SvgElementType::Svg);
        root.children_mut().push(defs);
        root.children_mut().push(g);

        let bytes = compile(&root, 0.0);
        let grads = payloads(&bytes, OP_SET_FILL_LINEAR_GRADIENT);
        assert_eq!(grads.len(), 1);
        // 5 chars * 10px * 0.60em (monospace) = 30px width -> x2 = 10 + 30 = 40.0
        assert!((f32_at(&grads[0], 2) - 40.0).abs() < 1e-4);
    }
}

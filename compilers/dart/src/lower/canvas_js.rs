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

//! Animated `CustomPainter`s: a painter driven by a repeating
//! `AnimationController` (`CustomPainter(repaint: controller)`, desugared to
//! an `AnimatedClock` argument by `idioms.rs`) lowers to an animated
//! `<canvas animate targetFps onDraw={(ctx, frame) => ...}>` whose `onDraw` is
//! the painter's `paint()` body compiled to Canvas 2D calls, run every frame.
//!
//! The supported subset is what painters draw with: local `final` / `var`
//! values, `for` loops, `if` / `else`, `dart:math`, `Paint()` cascades,
//! `Path()` with `moveTo` / `lineTo` / `quadraticBezierTo` / `cubicTo` /
//! `close`, and `canvas.drawPath` / `drawLine` / `drawCircle` / `drawRect`.
//! `size.width` / `size.height` are the canvas's, and the controller's
//! `value` is its position in the current cycle (`0..1`, back to `0` again
//! for `repeat(reverse: true)`). Anything else is `AE2010`, never a canvas
//! that silently draws less than the painter does.

use crate::ast::{ClassDecl, DartCode};
use crate::expr::lower_dart_expr;
use crate::lower::styles::{extract_until_closing_paren, split_comma_top_level};
use crate::lower::vector_canvas::{
    bind_painter_constructor_args, extract_paint_param_names, extract_until_closing_brace,
    parse_offset_expr, parse_paint_expr, parse_rect_expr, resolve_paint_arg,
    split_paint_top_statements, try_split_local_decl, try_split_method_call, LoweredPaint,
};
use std::collections::BTreeMap;

/// The default frame rate of an animated painter (decision D4 in the parity
/// plan): 60, the display rate a Flutter `Ticker` runs at.
pub const DEFAULT_TARGET_FPS: u32 = 60;

/// An animated painter invocation compiled to Canvas 2D.
#[derive(Debug, Default, PartialEq)]
pub struct AnimatedPaint {
    /// The `onDraw` body (`(ctx, frame) => { <body> }`).
    pub body: String,
    pub target_fps: u32,
}

/// Whether `painter` (`_WavePainter(AnimatedClock(...))`) passes a
/// repeating controller.
pub fn is_animated_painter(painter: &DartCode) -> bool {
    let mut found = false;
    painter.tree().walk(&mut |n| {
        if n.call_ident() == Some("AnimatedClock") {
            found = true;
        }
    });
    found
}

/// Compiles the painter `painter` instantiates to an `onDraw` body.
/// `Err` lists what the subset does not cover (`AE2010`).
pub fn compile_animated_painter(
    painter: &DartCode,
    painters: &BTreeMap<String, ClassDecl>,
) -> Result<AnimatedPaint, Vec<String>> {
    let trimmed = painter.as_str().trim().trim_start_matches("const ").trim();
    let node = painter.expr().without_const();
    let Some((callee, args)) = node.call() else {
        return Err(vec![format!("`{trimmed}` is not a painter constructor call")]);
    };
    let Some(cls_name) = callee.ident() else {
        return Err(vec![format!("`{trimmed}` is not a painter constructor call")]);
    };
    let Some(cls) = painters.get(cls_name) else {
        return Err(vec![format!("`{cls_name}` is not a `CustomPainter` in this screen")]);
    };
    let bindings = bind_painter_constructor_args(cls, args, painter.file());
    compile_paint_method(cls, &bindings)
}

fn compile_paint_method(
    cls: &ClassDecl,
    bindings: &BTreeMap<String, String>,
) -> Result<AnimatedPaint, Vec<String>> {
    let Some(paint) = cls.methods.iter().find(|m| m.name == "paint") else {
        return Err(vec![format!("`{}` has no `paint(Canvas, Size)` method", cls.name)]);
    };
    let (canvas, size) = extract_paint_param_names(&paint.params_source);
    let raw = paint.body_source.as_str().trim();
    let inner = raw.strip_prefix('{').and_then(|s| s.strip_suffix('}')).unwrap_or(raw);
    let mut body = crate::lower::widgets::substitute_dart_identifiers(inner, bindings);
    body = body
        .replace(&format!("{size}.width"), "frame.width")
        .replace(&format!("{size}.height"), "frame.height")
        .replace(&format!("{size}.shortestSide"), "Math.min(frame.width, frame.height)");
    body = replace_clock_reads(&body);
    body = replace_pointer_reads(&body);
    let mut cx = Emit {
        canvas,
        texts: BTreeMap::new(),
        paints: BTreeMap::new(),
        paths: Vec::new(),
        errors: Vec::new(),
    };
    let mut out = vec!["ctx.clearRect(0, 0, frame.width, frame.height);".to_string()];
    cx.block(&body, &mut out);
    if !cx.errors.is_empty() {
        return Err(cx.errors);
    }
    let mut js = out.join(" ");
    for (name, tp) in &cx.texts {
        js = js.replace(&format!("{name}.width"), &format!("{name}__w"));
        let size = tp.font.trim_matches('\'').trim_end_matches("px sans-serif");
        js = js.replace(&format!("{name}.height"), size);
    }
    Ok(AnimatedPaint { body: js, target_fps: DEFAULT_TARGET_FPS })
}

/// `(AnimatedClock(durationMs: d, reverse: r)).value` -> the controller's
/// position in its cycle at `frame.t` seconds.
fn replace_clock_reads(body: &str) -> String {
    let mut out = body.to_string();
    let needle = "(AnimatedClock(";
    while let Some(p) = out.find(needle) {
        let args_start = p + needle.len();
        let args = extract_until_closing_paren(&out[args_start..]);
        let after = args_start + args.len() + 2; // `))`
        let mut duration = 1000.0;
        let mut reverse = false;
        for part in split_comma_top_level(&args) {
            match part.split_once(':').map(|(k, v)| (k.trim(), v.trim())) {
                Some(("durationMs", v)) => duration = v.parse().unwrap_or(1000.0),
                Some(("reverse", v)) => reverse = v == "true",
                _ => {}
            }
        }
        let phase = format!("(frame.t * 1000 / {duration})");
        let value = if reverse {
            format!("(1 - Math.abs(({phase} % 2) - 1))")
        } else {
            format!("({phase} % 1)")
        };
        let rest = &out[after.min(out.len())..];
        let (value, consumed) = match rest.strip_prefix(".value") {
            Some(_) => (value, ".value".len()),
            None => (value, 0),
        };
        out.replace_range(p..after + consumed, &value);
    }
    out
}

/// `(AnimatedPointer(axis: 'x'))` -> the canvas pointer's `x` while it is down, else
/// `null`; `axis: 'xy'` -> the pointer itself (`.dx` / `.dy` read as `.x` / `.y`).
fn replace_pointer_reads(body: &str) -> String {
    let x = "(frame.pointer.isDown ? frame.pointer.x : null)";
    let xy = "(frame.pointer.isDown ? frame.pointer : null)";
    let mut out = body
        .replace("(AnimatedPointer(axis: 'x'))", x)
        .replace("(AnimatedPointer(axis: 'xy'))", xy);
    if out.contains(xy) {
        out = out
            .replace("!.dx", ".x")
            .replace("!.dy", ".y")
            .replace(".dx", ".x")
            .replace(".dy", ".y");
    }
    out
}

/// A `TextPainter(text: TextSpan(text: t, style: TextStyle(fontSize: n, color: c)))` local.
#[derive(Clone)]
struct TextPaint {
    text: String,
    font: String,
    color: String,
}

struct Emit {
    canvas: String,
    texts: BTreeMap<String, TextPaint>,
    paints: BTreeMap<String, LoweredPaint>,
    /// `Path()` locals; the canvas has one current path, so only the most
    /// recently started one can be drawn.
    paths: Vec<String>,
    errors: Vec<String>,
}

impl Emit {
    fn block(&mut self, block: &str, out: &mut Vec<String>) {
        for raw in split_paint_top_statements(block) {
            let stmt = raw.trim();
            if !stmt.is_empty() {
                self.statement(stmt, out);
            }
        }
    }

    fn statement(&mut self, stmt: &str, out: &mut Vec<String>) {
        let clean = stmt.trim().trim_end_matches(';').trim();
        if let Some(rest) = clean.strip_prefix("for") {
            if rest.trim_start().starts_with('(') {
                return self.for_loop(clean, out);
            }
        }
        if let Some(rest) = clean.strip_prefix("if") {
            if rest.trim_start().starts_with('(') {
                return self.if_else(clean, out);
            }
        }
        if clean == "return" {
            out.push("return;".to_string());
            return;
        }
        if let Some((name, rhs)) = try_split_local_decl(clean) {
            let rhs = rhs.trim();
            if rhs.starts_with("Paint(") {
                self.paints.insert(name, parse_paint_expr(rhs));
                return;
            }
            if rhs.starts_with("TextPainter(") {
                match text_paint(rhs) {
                    Some(tp) => {
                        out.push(format!("ctx.font = {};", tp.font));
                        out.push(format!("const {name}__w = ctx.measureText({}).width;", tp.text));
                        self.texts.insert(name, tp);
                    }
                    None => self.errors.push(format!(
                        "`{rhs}`: give the `TextPainter` a `TextSpan(text: ..., style: TextStyle(fontSize: ...))`"
                    )),
                }
                return;
            }
            if rhs.starts_with("Path(") {
                if rhs != "Path()" {
                    self.errors.push(format!(
                        "`{rhs}`: build the path with statements (`{name}.moveTo(...)`)"
                    ));
                }
                self.paths.push(name);
                out.push("ctx.beginPath();".to_string());
                return;
            }
            let kw = if clean.starts_with("var ") { "let" } else { "const" };
            out.push(format!("{kw} {name} = {};", js_expr(rhs)));
            return;
        }
        if let Some((recv, method, args)) = try_split_method_call(clean) {
            if self.paths.contains(&recv) {
                return self.path_call(&recv, &method, &args, out);
            }
            if recv == self.canvas {
                return self.draw_call(&method, &args, clean, out);
            }
            if let Some(tp) = self.texts.get(&recv).cloned() {
                if method == "paint" {
                    let a = split_args(&args);
                    if let Some((x, y)) = a.get(1).and_then(|o| parse_offset_expr(o.trim())) {
                        out.push(format!(
                            "ctx.font = {}; ctx.fillStyle = {}; ctx.textBaseline = 'top'; ctx.fillText({}, {}, {});",
                            tp.font,
                            tp.color,
                            tp.text,
                            finish_js(&x),
                            finish_js(&y)
                        ));
                        return;
                    }
                }
                if method == "layout" {
                    return;
                }
            }
        }
        // `canvas.save();` and friends with no arguments split as calls above; a bare
        // `textPainter.layout()` cascade is folded into the declaration.
        // `x += 6;`, `y = ...;` on a local.
        if clean.contains('=') && !clean.contains("==") && !clean.contains('(') {
            out.push(format!("{};", js_expr(clean)));
            return;
        }
        self.errors.push(format!("`{clean}` is not in the animated painter subset"));
    }

    fn for_loop(&mut self, stmt: &str, out: &mut Vec<String>) {
        let open = stmt.find('(').unwrap_or(0);
        let header = extract_until_closing_paren(&stmt[open + 1..]);
        let after = &stmt[open + 1 + header.len() + 1..];
        let Some(brace) = after.find('{') else {
            self.errors.push(format!("`{stmt}`: write the loop body in braces"));
            return;
        };
        let body = extract_until_closing_brace(&after[brace + 1..]);
        let header = header
            .split(';')
            .map(|part| {
                let p = part.trim();
                let p = ["var ", "final ", "int ", "double ", "num "]
                    .iter()
                    .find_map(|kw| p.strip_prefix(kw).map(|r| format!("let {r}")))
                    .unwrap_or_else(|| p.to_string());
                js_expr_keep_let(&p)
            })
            .collect::<Vec<_>>()
            .join("; ");
        out.push(format!("for ({header}) {{"));
        self.block(&body, out);
        out.push("}".to_string());
    }

    fn if_else(&mut self, stmt: &str, out: &mut Vec<String>) {
        let open = stmt.find('(').unwrap_or(0);
        let cond = extract_until_closing_paren(&stmt[open + 1..]);
        let after = stmt[open + 1 + cond.len() + 1..].trim_start();
        let (then_body, rest) = match after.strip_prefix('{') {
            Some(b) => {
                let body = extract_until_closing_brace(b);
                (body.clone(), b[body.len() + 1..].trim_start().to_string())
            }
            None => {
                let end = after.find(';').unwrap_or(after.len());
                (
                    after[..end].to_string(),
                    after[end..].trim_start_matches(';').trim_start().to_string(),
                )
            }
        };
        out.push(format!("if ({}) {{", js_expr(&cond)));
        self.block(&then_body, out);
        out.push("}".to_string());
        if let Some(else_part) = rest.strip_prefix("else") {
            let else_part = else_part.trim_start();
            out.push("else {".to_string());
            if let Some(b) = else_part.strip_prefix('{') {
                self.block(&extract_until_closing_brace(b), out);
            } else {
                self.statement(else_part, out);
            }
            out.push("}".to_string());
        }
    }

    fn path_call(&mut self, path: &str, method: &str, args: &str, out: &mut Vec<String>) {
        if self.paths.last().map(String::as_str) != Some(path) {
            self.errors.push(format!(
                "`{path}.{method}(...)` after another `Path()` was started: build one path at a time"
            ));
            return;
        }
        let a: Vec<String> = split_args(args).iter().map(|x| js_expr(x)).collect();
        let call = match (method, a.len()) {
            ("moveTo", 2) => format!("ctx.moveTo({}, {});", a[0], a[1]),
            ("lineTo", 2) => format!("ctx.lineTo({}, {});", a[0], a[1]),
            ("quadraticBezierTo", 4) => {
                format!("ctx.quadraticCurveTo({}, {}, {}, {});", a[0], a[1], a[2], a[3])
            }
            ("cubicTo", 6) => format!(
                "ctx.bezierCurveTo({}, {}, {}, {}, {}, {});",
                a[0], a[1], a[2], a[3], a[4], a[5]
            ),
            ("close", 0) => "ctx.closePath();".to_string(),
            _ => {
                self.errors.push(format!(
                    "`{path}.{method}({args})` is not in the animated painter subset"
                ));
                return;
            }
        };
        out.push(call);
    }

    fn draw_call(&mut self, method: &str, args: &str, stmt: &str, out: &mut Vec<String>) {
        let a = split_args(args);
        match (method, a.len()) {
            ("drawPath", 2) => {
                let paint = resolve_paint_arg(a[1].trim(), &self.paints);
                out.push(apply_paint(&paint));
            }
            ("drawCircle", 3) => {
                let Some((x, y)) = parse_offset_expr(a[0].trim()) else {
                    return self.errors.push(format!("`{stmt}`: pass an `Offset(x, y)` center"));
                };
                let r = js_expr(a[1].trim());
                out.push(format!("ctx.beginPath(); ctx.arc({x}, {y}, {r}, 0, Math.PI * 2);"));
                out.push(apply_paint(&resolve_paint_arg(a[2].trim(), &self.paints)));
            }
            ("drawLine", 3) => {
                let (Some((x1, y1)), Some((x2, y2))) =
                    (parse_offset_expr(a[0].trim()), parse_offset_expr(a[1].trim()))
                else {
                    return self.errors.push(format!("`{stmt}`: pass `Offset(x, y)` end points"));
                };
                out.push(format!(
                    "ctx.beginPath(); ctx.moveTo({x1}, {y1}); ctx.lineTo({x2}, {y2});"
                ));
                let mut paint = resolve_paint_arg(a[2].trim(), &self.paints);
                paint.is_stroke = true;
                out.push(apply_paint(&paint));
            }
            ("save", 0) => out.push("ctx.save();".to_string()),
            ("restore", 0) => out.push("ctx.restore();".to_string()),
            ("translate", 2) => {
                out.push(format!("ctx.translate({}, {});", js_expr(&a[0]), js_expr(&a[1])))
            }
            ("scale", 1) => out.push(format!("ctx.scale({0}, {0});", js_expr(&a[0]))),
            ("scale", 2) => out.push(format!("ctx.scale({}, {});", js_expr(&a[0]), js_expr(&a[1]))),
            ("rotate", 1) => out.push(format!("ctx.rotate({});", js_expr(&a[0]))),
            ("drawRect", 2) => {
                let Some(r) = parse_rect_expr(a[0].trim()) else {
                    return self.errors.push(format!("`{stmt}`: pass a `Rect.fromLTWH(...)`"));
                };
                out.push(format!("ctx.beginPath(); ctx.rect({}, {}, {}, {});", r.x, r.y, r.w, r.h));
                out.push(apply_paint(&resolve_paint_arg(a[1].trim(), &self.paints)));
            }
            _ => self.errors.push(format!("`{stmt}` is not in the animated painter subset")),
        }
        if method == "drawPath" {
            self.paths.clear();
        }
    }
}

/// Top-level call arguments, without the empty one a trailing comma leaves.
fn split_args(args: &str) -> Vec<String> {
    split_comma_top_level(args).into_iter().filter(|a| !a.trim().is_empty()).collect()
}

/// The style writes and the fill or stroke a `Paint` draws with.
fn apply_paint(paint: &LoweredPaint) -> String {
    if paint.is_stroke {
        let mut s = format!(
            "ctx.strokeStyle = {}; ctx.lineWidth = {};",
            paint.color_tsx, paint.stroke_width_tsx
        );
        if let Some(cap) = &paint.stroke_cap {
            s.push_str(&format!(" ctx.lineCap = '{cap}';"));
        }
        if let Some(join) = &paint.stroke_join {
            s.push_str(&format!(" ctx.lineJoin = '{join}';"));
        }
        s.push_str(" ctx.stroke();");
        s
    } else {
        format!("ctx.fillStyle = {}; ctx.fill();", paint.color_tsx)
    }
}

/// The `TextPainter(...)` a local is initialized with.
fn text_paint(rhs: &str) -> Option<TextPaint> {
    let span_at = rhs.find("TextSpan(")?;
    let span_args = extract_until_closing_paren(&rhs[span_at + "TextSpan(".len()..]);
    let mut text = None;
    let mut size = "14".to_string();
    let mut color = "'#000000'".to_string();
    for part in split_comma_top_level(&span_args) {
        let Some((k, v)) = part.split_once(':') else { continue };
        match k.trim() {
            "text" => text = Some(js_expr(v.trim())),
            "style" => {
                let v = v.trim().trim_start_matches("const ").trim();
                let inner = v.strip_prefix("TextStyle(").map(extract_until_closing_paren)?;
                for sp in split_comma_top_level(&inner) {
                    let Some((sk, sv)) = sp.split_once(':') else { continue };
                    match sk.trim() {
                        "fontSize" => size = sv.trim().to_string(),
                        "color" => {
                            color = crate::expr::const_fold::fold_dart_color(sv.trim())
                                .map(|c| format!("'{c}'"))
                                .unwrap_or_else(|| js_expr(sv.trim()))
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    Some(TextPaint { text: text?, font: format!("'{size}px sans-serif'"), color })
}

/// A Dart expression as JavaScript: `dart:math` is `Math`, `pi` is
/// `Math.PI`, `==` is `===`.
fn js_expr(dart: &str) -> String {
    let lowered = lower_dart_expr(dart.trim());
    finish_js(&lowered)
}

fn js_expr_keep_let(dart: &str) -> String {
    match dart.strip_prefix("let ") {
        Some(rest) => format!("let {}", js_expr(rest)),
        None => js_expr(dart),
    }
}

fn finish_js(s: &str) -> String {
    let mut out = s.replace("math.", "Math.");
    for (from, to) in [("Math.pi", "Math.PI"), ("Math.e ", "Math.E ")] {
        out = out.replace(from, to);
    }
    // A bare `pi` (`import 'dart:math';`).
    let mut result = String::with_capacity(out.len());
    let bytes: Vec<char> = out.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.';
        if bytes[i] == 'p'
            && bytes.get(i + 1) == Some(&'i')
            && (i == 0 || !is_word(bytes[i - 1]))
            && !matches!(bytes.get(i + 2), Some(c) if is_word(*c))
        {
            result.push_str("Math.PI");
            i += 2;
            continue;
        }
        result.push(bytes[i]);
        i += 1;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_reads_follow_the_controller_cycle() {
        assert_eq!(
            replace_clock_reads("(AnimatedClock(durationMs: 2000, reverse: false)).value * 2"),
            "((frame.t * 1000 / 2000) % 1) * 2"
        );
        assert_eq!(
            replace_clock_reads("(AnimatedClock(durationMs: 500, reverse: true)).value"),
            "(1 - Math.abs(((frame.t * 1000 / 500) % 2) - 1))"
        );
    }

    #[test]
    fn bare_pi_is_math_pi() {
        assert_eq!(finish_js("2 * pi + math.sin(x)"), "2 * Math.PI + Math.sin(x)");
        assert_eq!(finish_js("spin(x)"), "spin(x)");
    }
}

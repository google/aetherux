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

//! Compile-time constant evaluator for Swift expressions, static ranges, and colors.

use crate::ast::{BinOp, Expr, UnaryOp};
use crate::expr::ExprLowerContext;

/// Evaluate a compile-time constant integer expression.
pub fn eval_const_int(expr: &Expr) -> Option<i64> {
    match expr {
        Expr::IntLit(v, _) => Some(*v),
        Expr::Unary { op: UnaryOp::Neg, expr: inner, .. } => eval_const_int(inner).map(|v| -v),
        Expr::Unary { op: UnaryOp::Pos, expr: inner, .. } => eval_const_int(inner),
        Expr::Call { callee, args, .. } if args.len() == 1 => {
            if let Expr::Ident(fn_name, _) = callee.as_ref() {
                if matches!(fn_name.as_str(), "Int" | "CGFloat") {
                    return eval_const_int(&args[0].value);
                }
            }
            None
        }
        Expr::Binary { op, left, right, .. } => {
            let l = eval_const_int(left)?;
            let r = eval_const_int(right)?;
            match op {
                BinOp::Add => Some(l.wrapping_add(r)),
                BinOp::Sub => Some(l.wrapping_sub(r)),
                BinOp::Mul => Some(l.wrapping_mul(r)),
                BinOp::Div if r != 0 => Some(l / r),
                BinOp::Rem if r != 0 => Some(l % r),
                BinOp::BitAnd => Some(l & r),
                BinOp::BitOr => Some(l | r),
                BinOp::BitXor => Some(l ^ r),
                BinOp::Shl => Some(l.wrapping_shl(r as u32)),
                BinOp::Shr => Some(l.wrapping_shr(r as u32)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Evaluate a compile-time constant floating-point expression.
pub fn eval_const_float(expr: &Expr) -> Option<f64> {
    match expr {
        Expr::FloatLit(v, _) => Some(*v),
        Expr::IntLit(v, _) => Some(*v as f64),
        Expr::Unary { op: UnaryOp::Neg, expr: inner, .. } => eval_const_float(inner).map(|v| -v),
        Expr::Unary { op: UnaryOp::Pos, expr: inner, .. } => eval_const_float(inner),
        Expr::LeadingDot { name, .. } if name == "pi" => Some(std::f64::consts::PI),
        Expr::Member { target, name, .. } if name == "pi" => {
            if let Expr::Ident(t, _) = target.as_ref() {
                if matches!(t.as_str(), "Double" | "CGFloat" | "Float") {
                    return Some(std::f64::consts::PI);
                }
            }
            None
        }
        Expr::Call { callee, args, .. } if args.len() == 1 => {
            if let Expr::Ident(fn_name, _) = callee.as_ref() {
                if matches!(fn_name.as_str(), "CGFloat" | "Double" | "Float") {
                    return eval_const_float(&args[0].value);
                }
            }
            None
        }
        Expr::Binary { op, left, right, .. } => {
            let l = eval_const_float(left)?;
            let r = eval_const_float(right)?;
            match op {
                BinOp::Add => Some(l + r),
                BinOp::Sub => Some(l - r),
                BinOp::Mul => Some(l * r),
                BinOp::Div if r != 0.0 => Some(l / r),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Evaluate a compile-time constant integer expression using `ctx` aliases.
pub fn eval_const_int_with_ctx(expr: &Expr, ctx: &ExprLowerContext) -> Option<i64> {
    let resolved = ctx.resolve_expr(expr);
    match resolved {
        Expr::IntLit(v, _) => Some(*v),
        Expr::Unary { op: UnaryOp::Neg, expr: inner, .. } => {
            eval_const_int_with_ctx(inner, ctx).map(|v| -v)
        }
        Expr::Unary { op: UnaryOp::Pos, expr: inner, .. } => eval_const_int_with_ctx(inner, ctx),
        Expr::Call { callee, args, .. } if args.len() == 1 => {
            if let Expr::Ident(fn_name, _) = callee.as_ref() {
                if matches!(fn_name.as_str(), "Int" | "CGFloat") {
                    return eval_const_int_with_ctx(&args[0].value, ctx);
                }
            }
            None
        }
        Expr::Subscript { target, args, .. } if args.len() == 1 => {
            let idx = eval_const_int_with_ctx(&args[0].value, ctx)?;
            if idx < 0 {
                return None;
            }
            if let Expr::ArrayLit(items, _) = ctx.resolve_expr(target) {
                return items.get(idx as usize).and_then(|e| eval_const_int_with_ctx(e, ctx));
            }
            None
        }
        Expr::Binary { op, left, right, .. } => {
            let l = eval_const_int_with_ctx(left, ctx)?;
            let r = eval_const_int_with_ctx(right, ctx)?;
            match op {
                BinOp::Add => Some(l.wrapping_add(r)),
                BinOp::Sub => Some(l.wrapping_sub(r)),
                BinOp::Mul => Some(l.wrapping_mul(r)),
                BinOp::Div if r != 0 => Some(l / r),
                BinOp::Rem if r != 0 => Some(l % r),
                BinOp::BitAnd => Some(l & r),
                BinOp::BitOr => Some(l | r),
                BinOp::BitXor => Some(l ^ r),
                BinOp::Shl => Some(l.wrapping_shl(r as u32)),
                BinOp::Shr => Some(l.wrapping_shr(r as u32)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Evaluate a compile-time constant float expression using `ctx` aliases.
pub fn eval_const_float_with_ctx(expr: &Expr, ctx: &ExprLowerContext) -> Option<f64> {
    if let Some(iv) = eval_const_int_with_ctx(expr, ctx) {
        return Some(iv as f64);
    }
    let resolved = ctx.resolve_expr(expr);
    match resolved {
        Expr::FloatLit(v, _) => Some(*v),
        Expr::IntLit(v, _) => Some(*v as f64),
        Expr::Unary { op: UnaryOp::Neg, expr: inner, .. } => {
            eval_const_float_with_ctx(inner, ctx).map(|v| -v)
        }
        Expr::Unary { op: UnaryOp::Pos, expr: inner, .. } => eval_const_float_with_ctx(inner, ctx),
        Expr::LeadingDot { name, .. } if name == "pi" => Some(std::f64::consts::PI),
        Expr::Member { target, name, .. } if name == "pi" => {
            if let Expr::Ident(t, _) = target.as_ref() {
                if matches!(t.as_str(), "Double" | "CGFloat" | "Float") {
                    return Some(std::f64::consts::PI);
                }
            }
            None
        }
        Expr::Call { callee, args, .. } if args.len() == 1 => {
            if let Expr::Ident(fn_name, _) = callee.as_ref() {
                if matches!(fn_name.as_str(), "CGFloat" | "Double" | "Float") {
                    return eval_const_float_with_ctx(&args[0].value, ctx);
                }
            }
            None
        }
        Expr::Binary { op, left, right, .. } => {
            let l = eval_const_float_with_ctx(left, ctx)?;
            let r = eval_const_float_with_ctx(right, ctx)?;
            match op {
                BinOp::Add => Some(l + r),
                BinOp::Sub => Some(l - r),
                BinOp::Mul => Some(l * r),
                BinOp::Div if r != 0.0 => Some(l / r),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Evaluate a static integer range (`a...b`, `a..<b`, `stride(...)`, `.reversed()`) into
/// `Vec<i64>`.
pub fn eval_static_int_range_with_ctx(expr: &Expr, ctx: &ExprLowerContext) -> Option<Vec<i64>> {
    let resolved = ctx.resolve_expr(expr);
    match resolved {
        Expr::Binary { op: BinOp::ClosedRange, left, right, .. } => {
            let start = eval_const_int_with_ctx(left, ctx)?;
            let end = eval_const_int_with_ctx(right, ctx)?;
            if end >= start && (end - start) <= 256 {
                Some((start..=end).collect())
            } else {
                None
            }
        }
        Expr::Binary { op: BinOp::HalfOpenRange, left, right, .. } => {
            let start = eval_const_int_with_ctx(left, ctx)?;
            let end = eval_const_int_with_ctx(right, ctx)?;
            if end >= start && (end - start) <= 256 {
                Some((start..end).collect())
            } else {
                None
            }
        }
        Expr::Call { callee, args, .. } => {
            if let Expr::Ident(fn_name, _) = callee.as_ref() {
                if fn_name == "stride" && args.len() == 3 {
                    let from = eval_const_int_with_ctx(&args[0].value, ctx)?;
                    let bound = eval_const_int_with_ctx(&args[1].value, ctx)?;
                    let step = eval_const_int_with_ctx(&args[2].value, ctx)?;
                    if step == 0 {
                        return None;
                    }
                    let is_through = args[1].label.as_deref() == Some("through");
                    let mut out = Vec::new();
                    let mut cur = from;
                    while (step > 0 && (if is_through { cur <= bound } else { cur < bound }))
                        || (step < 0 && (if is_through { cur >= bound } else { cur > bound }))
                    {
                        if out.len() > 256 {
                            return None;
                        }
                        out.push(cur);
                        cur += step;
                    }
                    return Some(out);
                }
            }
            if let Expr::Member { target, name, .. } = callee.as_ref() {
                if name == "reversed" && args.is_empty() {
                    let mut base = eval_static_int_range_with_ctx(target, ctx)?;
                    base.reverse();
                    return Some(base);
                }
            }
            None
        }
        _ => None,
    }
}

pub fn eval_static_int(expr: &Expr) -> Option<i64> {
    eval_const_int(expr)
}

pub fn eval_static_float(expr: &Expr) -> Option<f64> {
    eval_const_float(expr)
}

/// Folds a 24-bit RGB or 32-bit ARGB integer (`0xFF2563EB` or `0x2563EB`) into a CSS color string,
/// optionally multiplied by `opacity` (`0.0..=1.0`).
pub fn fold_hex_color_int(raw: i64, opacity_override: Option<f64>) -> String {
    let u = (raw as u64) & 0xFFFF_FFFF;
    if u == 0 && opacity_override.is_none() {
        return "transparent".to_string();
    }
    let has_alpha_byte = (raw as u64) > 0xFF_FFFF;
    let a_byte = if has_alpha_byte { ((u >> 24) & 0xFF) as u8 } else { 0xFF };
    let r = ((u >> 16) & 0xFF) as u8;
    let g = ((u >> 8) & 0xFF) as u8;
    let b = (u & 0xFF) as u8;

    let base_alpha = if a_byte == 0 && !has_alpha_byte { 1.0 } else { a_byte as f64 / 255.0 };
    let effective_alpha = match opacity_override {
        Some(op) => (base_alpha * op).clamp(0.0, 1.0),
        None => base_alpha,
    };

    if effective_alpha <= 0.0 {
        "transparent".to_string()
    } else if effective_alpha >= 0.999 {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        let rounded = (effective_alpha * 100.0).round() / 100.0;
        format!("rgba({r}, {g}, {b}, {rounded})")
    }
}

/// Folds SwiftUI `Color(red: 0.2, green: 0.4, blue: 0.8, opacity: 1.0)` (unit floats `0..=1`
/// OR 0..=255 integer components when `> 1.0`) into a CSS color string.
pub fn fold_swift_rgb_color(r: f64, g: f64, b: f64, opacity: Option<f64>) -> String {
    let is_unit = r <= 1.0
        && g <= 1.0
        && b <= 1.0
        && (r.fract() != 0.0
            || g.fract() != 0.0
            || b.fract() != 0.0
            || (r <= 1.0 && g <= 1.0 && b <= 1.0));
    let scale = if is_unit && (r <= 1.0 && g <= 1.0 && b <= 1.0) {
        // Distinguish `Color(red: 0.1, green: 0.5, blue: 0.9)` (0..1) from `Color(r: 255, g: 128,
        // b: 0)`
        255.0
    } else {
        1.0
    };
    let rc = (r * scale).round().clamp(0.0, 255.0) as u8;
    let gc = (g * scale).round().clamp(0.0, 255.0) as u8;
    let bc = (b * scale).round().clamp(0.0, 255.0) as u8;
    match opacity {
        Some(alpha) if alpha < 0.999 => {
            if alpha <= 0.0 {
                "transparent".to_string()
            } else {
                let rounded = (alpha * 100.0).round() / 100.0;
                format!("rgba({rc}, {gc}, {bc}, {rounded})")
            }
        }
        _ => format!("#{rc:02x}{gc:02x}{bc:02x}"),
    }
}

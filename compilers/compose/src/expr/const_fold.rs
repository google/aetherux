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

//! Compile-time constant evaluator for Kotlin expressions and static ranges.

use crate::ast::{BinOp, Expr, UnaryOp};
use crate::expr::ExprLowerContext;

/// Evaluate a compile-time constant integer expression.
pub fn eval_const_int(expr: &Expr) -> Option<i64> {
    match expr {
        Expr::IntLit(v, _) => Some(*v),
        Expr::Unary { op: UnaryOp::Neg, expr: inner, .. } => eval_const_int(inner).map(|v| -v),
        Expr::Unary { op: UnaryOp::Pos, expr: inner, .. } => eval_const_int(inner),
        Expr::Member { target, name, .. } if matches!(name.as_str(), "dp" | "sp") => {
            eval_const_int(target)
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
                _ => None,
            }
        }
        _ => None,
    }
}

/// Evaluate a compile-time constant floating-point expression (including `.dp` / `.sp` stripped).
pub fn eval_const_float(expr: &Expr) -> Option<f64> {
    match expr {
        Expr::FloatLit(v, _) => Some(*v),
        Expr::IntLit(v, _) => Some(*v as f64),
        Expr::Unary { op: UnaryOp::Neg, expr: inner, .. } => eval_const_float(inner).map(|v| -v),
        Expr::Unary { op: UnaryOp::Pos, expr: inner, .. } => eval_const_float(inner),
        Expr::Member { target, name, .. } if matches!(name.as_str(), "dp" | "sp") => {
            eval_const_float(target)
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

/// Evaluate a static integer range (`a..b`, `a until b`, `a downTo b`, `... step s`) into a
/// `Vec<i64>`.
pub fn eval_static_int_range(expr: &Expr) -> Option<Vec<i64>> {
    match expr {
        Expr::Binary { op: BinOp::Range, left, right, .. } => {
            let start = eval_const_int(left)?;
            let end = eval_const_int(right)?;
            if end >= start && (end - start) <= 256 {
                Some((start..=end).collect())
            } else {
                None
            }
        }
        Expr::Binary { op: BinOp::RangeUntil, left, right, .. } => {
            let start = eval_const_int(left)?;
            let end = eval_const_int(right)?;
            if end >= start && (end - start) <= 256 {
                Some((start..end).collect())
            } else {
                None
            }
        }
        Expr::Call { callee, args, .. } if args.len() == 1 => {
            if let Expr::Member { target, name, .. } = callee.as_ref() {
                if name == "downTo" {
                    let start = eval_const_int(target)?;
                    let end = eval_const_int(&args[0].value)?;
                    if start >= end && (start - end) <= 256 {
                        return Some((end..=start).rev().collect());
                    }
                } else if name == "step" {
                    let step = eval_const_int(&args[0].value)?;
                    if step <= 0 {
                        return None;
                    }
                    let base = eval_static_int_range(target)?;
                    return Some(base.into_iter().step_by(step as usize).collect());
                }
            }
            None
        }
        _ => None,
    }
}

/// Evaluate a compile-time constant integer expression using `ctx` parameter/local aliases.
pub fn eval_const_int_with_ctx(expr: &Expr, ctx: &ExprLowerContext) -> Option<i64> {
    let resolved = ctx.resolve_expr(expr);
    match resolved {
        Expr::IntLit(v, _) => Some(*v),
        Expr::Unary { op: UnaryOp::Neg, expr: inner, .. } => {
            eval_const_int_with_ctx(inner, ctx).map(|v| -v)
        }
        Expr::Unary { op: UnaryOp::Pos, expr: inner, .. } => eval_const_int_with_ctx(inner, ctx),
        Expr::Member { target, name, .. } if matches!(name.as_str(), "dp" | "sp") => {
            eval_const_int_with_ctx(target, ctx)
        }
        Expr::Index { target, index, .. } => {
            let idx = eval_const_int_with_ctx(index, ctx)?;
            if idx < 0 {
                return None;
            }
            if let Expr::Call { callee, args, .. } = ctx.resolve_expr(target) {
                if let Expr::Ident(fn_name, _) = callee.as_ref() {
                    if matches!(
                        fn_name.as_str(),
                        "listOf"
                            | "mutableListOf"
                            | "mutableStateListOf"
                            | "arrayListOf"
                            | "arrayOf"
                            | "intArrayOf"
                    ) {
                        if let Some(arg) = args.get(idx as usize) {
                            return eval_const_int_with_ctx(&arg.value, ctx);
                        }
                    }
                }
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
                _ => None,
            }
        }
        _ => None,
    }
}

/// Evaluate a compile-time constant float expression using `ctx` parameter/local aliases.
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
        Expr::Member { target, name, .. } if matches!(name.as_str(), "dp" | "sp") => {
            eval_const_float_with_ctx(target, ctx)
        }
        Expr::Member { target, name, .. } => {
            if let Expr::Ident(obj, _) = ctx.resolve_expr(target) {
                let key = format!("{obj}.{name}");
                if let Some(aliased) = ctx.expr_aliases.get(&key) {
                    return eval_const_float_with_ctx(aliased, ctx);
                }
            }
            None
        }
        Expr::Call { callee, args, .. } if args.is_empty() => {
            if let Expr::Member { target, name, .. } = callee.as_ref() {
                if matches!(name.as_str(), "toPx" | "toFloat" | "toDouble") {
                    return eval_const_float_with_ctx(target, ctx);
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

/// Evaluate a static integer range (`a..b`, `a until b`, `a downTo b`, `... step s`) using `ctx`.
pub fn eval_static_int_range_with_ctx(expr: &Expr, ctx: &ExprLowerContext) -> Option<Vec<i64>> {
    let resolved = ctx.resolve_expr(expr);
    match resolved {
        Expr::Binary { op: BinOp::Range, left, right, .. } => {
            let start = eval_const_int_with_ctx(left, ctx)?;
            let end = eval_const_int_with_ctx(right, ctx)?;
            if end >= start && (end - start) <= 256 {
                Some((start..=end).collect())
            } else {
                None
            }
        }
        Expr::Binary { op: BinOp::RangeUntil, left, right, .. } => {
            let start = eval_const_int_with_ctx(left, ctx)?;
            let end = eval_const_int_with_ctx(right, ctx)?;
            if end >= start && (end - start) <= 256 {
                Some((start..end).collect())
            } else {
                None
            }
        }
        Expr::Call { callee, args, .. } if args.len() == 1 => {
            if let Expr::Member { target, name, .. } = callee.as_ref() {
                if name == "downTo" {
                    let start = eval_const_int_with_ctx(target, ctx)?;
                    let end = eval_const_int_with_ctx(&args[0].value, ctx)?;
                    if start >= end && (start - end) <= 256 {
                        return Some((end..=start).rev().collect());
                    }
                } else if name == "step" {
                    let step = eval_const_int_with_ctx(&args[0].value, ctx)?;
                    if step <= 0 {
                        return None;
                    }
                    let base = eval_static_int_range_with_ctx(target, ctx)?;
                    return Some(base.into_iter().step_by(step as usize).collect());
                } else if matches!(name.as_str(), "rangeTo" | "rangeUntil" | "until") {
                    let start = eval_const_int_with_ctx(target, ctx)?;
                    let end = eval_const_int_with_ctx(&args[0].value, ctx)?;
                    let end_incl = if name == "rangeTo" { end } else { end - 1 };
                    if end_incl >= start && (end_incl - start) <= 256 {
                        return Some((start..=end_incl).collect());
                    }
                }
            }
            None
        }
        _ => None,
    }
}

/// Evaluates whether two expressions are statically equal under `ctx`.
pub fn eval_static_expr_eq(a: &Expr, b: &Expr, ctx: &ExprLowerContext) -> Option<bool> {
    if let (Some(ia), Some(ib)) = (eval_const_int_with_ctx(a, ctx), eval_const_int_with_ctx(b, ctx))
    {
        return Some(ia == ib);
    }
    let ra = ctx.resolve_expr(a);
    let rb = ctx.resolve_expr(b);
    match (ra, rb) {
        (Expr::NullLit(_), Expr::NullLit(_)) => Some(true),
        (
            Expr::NullLit(_),
            Expr::StringLit(..) | Expr::IntLit(..) | Expr::FloatLit(..) | Expr::BoolLit(..),
        )
        | (
            Expr::StringLit(..) | Expr::IntLit(..) | Expr::FloatLit(..) | Expr::BoolLit(..),
            Expr::NullLit(_),
        ) => Some(false),
        (Expr::BoolLit(x, _), Expr::BoolLit(y, _)) => Some(x == y),
        (Expr::StringLit(x, _), Expr::StringLit(y, _)) => Some(x == y),
        (
            Expr::Binary { op: BinOp::To, left: la, right: ra_r, .. },
            Expr::Binary { op: BinOp::To, left: lb, right: rb_r, .. },
        ) => Some(eval_static_expr_eq(la, lb, ctx)? && eval_static_expr_eq(ra_r, rb_r, ctx)?),
        _ => None,
    }
}

/// Evaluates `target.contains(item)` or `item in target` at compile time when `target` is a static
/// collection (`setOf`, `listOf`, etc.) or static integer range.
pub fn eval_static_contains(target: &Expr, item: &Expr, ctx: &ExprLowerContext) -> Option<bool> {
    if let Some(iv) = eval_const_int_with_ctx(item, ctx) {
        if let Some(range) = eval_static_int_range_with_ctx(target, ctx) {
            return Some(range.contains(&iv));
        }
    }
    let resolved_target = ctx.resolve_expr(target);
    if let Expr::Call { callee, args, .. } = resolved_target {
        if let Expr::Ident(fn_name, _) = callee.as_ref() {
            if matches!(
                fn_name.as_str(),
                "setOf"
                    | "mutableSetOf"
                    | "hashSetOf"
                    | "linkedSetOf"
                    | "listOf"
                    | "mutableListOf"
                    | "arrayListOf"
                    | "arrayOf"
            ) {
                let mut all_resolved = true;
                for arg in args {
                    match eval_static_expr_eq(&arg.value, item, ctx) {
                        Some(true) => return Some(true),
                        Some(false) => {}
                        None => all_resolved = false,
                    }
                }
                if all_resolved {
                    return Some(false);
                }
            }
            if matches!(fn_name.as_str(), "emptySet" | "emptyList") {
                return Some(false);
            }
        }
    }
    None
}

/// Evaluate a compile-time constant boolean expression using `ctx` parameter/local aliases.
pub fn eval_static_bool(expr: &Expr, ctx: &ExprLowerContext) -> Option<bool> {
    let resolved = ctx.resolve_expr(expr);
    match resolved {
        Expr::BoolLit(b, _) => Some(*b),
        Expr::Unary { op: UnaryOp::Not, expr: inner, .. } => {
            eval_static_bool(inner, ctx).map(|b| !b)
        }
        Expr::Call { callee, args, .. } if args.len() == 1 => {
            if let Expr::Member { target, name, .. } = callee.as_ref() {
                if name == "contains" {
                    return eval_static_contains(target, &args[0].value, ctx);
                }
            }
            None
        }
        Expr::Binary { op, left, right, .. } => match op {
            BinOp::In => eval_static_contains(right, left, ctx),
            BinOp::NotIn => eval_static_contains(right, left, ctx).map(|b| !b),
            BinOp::And => match (eval_static_bool(left, ctx), eval_static_bool(right, ctx)) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (Some(true), Some(true)) => Some(true),
                _ => None,
            },
            BinOp::Or => match (eval_static_bool(left, ctx), eval_static_bool(right, ctx)) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            },
            BinOp::Eq | BinOp::NotEq | BinOp::RefEq | BinOp::RefNotEq => {
                let eq = eval_static_expr_eq(left, right, ctx)?;
                Some(if matches!(op, BinOp::Eq | BinOp::RefEq) { eq } else { !eq })
            }
            BinOp::Lt | BinOp::LtEq | BinOp::Gt | BinOp::GtEq => {
                let l = eval_const_int_with_ctx(left, ctx)?;
                let r = eval_const_int_with_ctx(right, ctx)?;
                Some(match op {
                    BinOp::Lt => l < r,
                    BinOp::LtEq => l <= r,
                    BinOp::Gt => l > r,
                    BinOp::GtEq => l >= r,
                    _ => unreachable!(),
                })
            }
            _ => None,
        },
        _ => None,
    }
}

pub fn eval_static_int(expr: &Expr) -> Option<i64> {
    eval_const_int(expr)
}

pub fn eval_static_float(expr: &Expr) -> Option<f64> {
    eval_const_float(expr)
}

/// Folds a 24-bit RGB or 32-bit ARGB integer (`0xFF2563EB` or `0xfffbeb`) into a CSS color string.
pub fn fold_argb_color_int(raw: i64) -> String {
    let u = (raw as u64) & 0xFFFF_FFFF;
    if u == 0 {
        return "transparent".to_string();
    }
    let a = ((u >> 24) & 0xFF) as u8;
    let r = ((u >> 16) & 0xFF) as u8;
    let g = ((u >> 8) & 0xFF) as u8;
    let b = (u & 0xFF) as u8;
    if a == 0 || a == 0xFF {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        let alpha = (a as f64 / 255.0 * 100.0).round() / 100.0;
        format!("rgba({r}, {g}, {b}, {alpha})")
    }
}

/// Folds 3-arg or 4-arg `Color(r, g, b, a)` into a CSS color string.
pub fn fold_rgb_color(r: i64, g: i64, b: i64, a: Option<f64>) -> String {
    let rc = r.clamp(0, 255);
    let gc = g.clamp(0, 255);
    let bc = b.clamp(0, 255);
    match a {
        Some(alpha) if alpha < 1.0 => format!("rgba({rc}, {gc}, {bc}, {alpha})"),
        _ => format!("#{rc:02x}{gc:02x}{bc:02x}"),
    }
}

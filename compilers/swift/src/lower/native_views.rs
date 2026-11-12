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

//! Lowers SwiftUI / Aether native viewport extensions (`ThreeLive`, `Lottie`,
//! `NativeMapView`, `Map`, `CameraView`, `NativeChart`, `NativeVideoPlayer`,
//! `NativeMarkdown`, `NativeWebView`, `NativeView`) into canonical TSX elements.

use crate::ast::{CallArg, ClosureExpr, Expr, Stmt};
use crate::expr::ExprLowerContext;
use crate::lower::actions::lower_action_handler;
use crate::lower::components::{format_opening_tag, lower_stmt_list_to_jsx};
use crate::lower::modifiers::{format_jsx_attr_val, wrap_with_outer_layers, LoweredViewModifiers};
use crate::lower::state_hooks::ExtractedHooks;

/// Returns `true` if `fn_name` is a native viewport extension view.
pub fn is_native_view_name(fn_name: &str) -> bool {
    matches!(
        fn_name,
        "ThreeLive"
            | "Lottie"
            | "NativeMapView"
            | "Map"
            | "CameraView"
            | "NativeChart"
            | "NativeVideoPlayer"
            | "NativeMarkdown"
            | "NativeWebView"
            | "NativeView"
    )
}

pub fn lower_native_view_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let tag_name = if fn_name == "Map" { "NativeMapView" } else { fn_name };

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.label.as_deref().unwrap_or(if fn_name == "NativeView" && idx == 0 {
            "type"
        } else {
            ""
        });
        if name.is_empty() {
            continue;
        }
        if fn_name == "NativeView" && matches!(name, "viewType" | "type" | "component") {
            view_mods.inner.attrs.push(("type".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            continue;
        }
        if name.starts_with("on") && name.chars().nth(2).is_some_and(|c| c.is_ascii_uppercase()) {
            let handler = lower_action_handler(&arg.value, name, ctx, hooks);
            view_mods.inner.attrs.push((name.to_string(), format!("{{{handler}}}")));
            continue;
        }
        if name == "fallback" {
            if let Expr::Closure(fl) = &arg.value {
                let fb_lines = lower_stmt_list_to_jsx(&fl.body, ctx, hooks, indent + 4);
                let fb_joined = fb_lines.iter().map(|s| s.trim()).collect::<Vec<_>>().join(" ");
                view_mods.inner.attrs.push(("fallback".to_string(), format!("{{{fb_joined}}}")));
                continue;
            }
        }
        view_mods.inner.attrs.push((name.to_string(), format_jsx_attr_val(&arg.value, ctx)));
    }

    if let Some(tc) = trailing_closure {
        let mut fallback_body: Option<&[Stmt]> = None;
        let mut other_stmts = Vec::new();
        for stmt in &tc.body {
            if let Stmt::Expr(Expr::Call { callee, trailing_closure: Some(fb_tc), .. }) = stmt {
                if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Fallback") {
                    fallback_body = Some(&fb_tc.body);
                    continue;
                }
            }
            other_stmts.push(stmt.clone());
        }

        if let Some(fb_stmts) = fallback_body {
            let fb_lines = lower_stmt_list_to_jsx(fb_stmts, ctx, hooks, 0);
            let fb_joined = fb_lines.iter().map(|s| s.trim()).collect::<Vec<_>>().join("\n");
            view_mods.inner.attrs.push(("fallback".to_string(), format!("{{{fb_joined}}}")));
        }

        if !other_stmts.is_empty() {
            let mut out = Vec::new();
            let open = format_opening_tag(tag_name, &view_mods.inner, false);
            out.push(format!("{pad}{open}"));
            out.extend(lower_stmt_list_to_jsx(&other_stmts, ctx, hooks, indent + 2));
            out.push(format!("{pad}</{tag_name}>"));
            return wrap_with_outer_layers(out, &view_mods.outer_wrappers, ctx, hooks, indent);
        }
    }

    let open = format_opening_tag(tag_name, &view_mods.inner, true);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

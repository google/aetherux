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

//! Lowers Compose third-party / native viewport extension composables
//! (`NativeChart`, `NativeVideoPlayer`, `NativeMarkdown`, `NativeMapView`,
//! `NativeWebView`, `CameraView`, `NativeView`) into canonical TSX elements.

use crate::ast::{CallArg, Expr, LambdaExpr, Stmt};
use crate::expr::ExprLowerContext;
use crate::lower::actions::lower_action_handler;
use crate::lower::components::{format_opening_tag, lower_stmt_list_to_jsx};
use crate::lower::modifiers::{format_jsx_attr_val, lower_modifier_chain};
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::styles::find_arg;

/// Returns `true` if `fn_name` is a native viewport extension composable.
pub fn is_native_view_composable(fn_name: &str) -> bool {
    matches!(
        fn_name,
        "NativeChart"
            | "NativeVideoPlayer"
            | "NativeMarkdown"
            | "NativeMapView"
            | "NativeWebView"
            | "CameraView"
            | "NativeView"
    )
}

/// Lowers a native view composable call into JSX lines.
pub fn lower_native_view_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(if fn_name == "NativeView" && idx == 0 {
            "type"
        } else {
            ""
        });
        if name.is_empty() || name == "modifier" {
            continue;
        }
        if fn_name == "NativeView" && matches!(name, "viewType" | "type" | "component") {
            modi.attrs.push(("type".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            continue;
        }
        if name.starts_with("on") && name.chars().nth(2).is_some_and(|c| c.is_ascii_uppercase()) {
            let handler = lower_action_handler(&arg.value, name, ctx, hooks);
            modi.attrs.push((name.to_string(), format!("{{{handler}}}")));
            continue;
        }
        if name == "fallback" {
            if let Expr::Lambda(fl) = &arg.value {
                let fb_lines = lower_stmt_list_to_jsx(&fl.body, ctx, hooks, indent + 4);
                let fb_joined = fb_lines.iter().map(|s| s.trim()).collect::<Vec<_>>().join(" ");
                modi.attrs.push(("fallback".to_string(), format!("{{{fb_joined}}}")));
                continue;
            }
        }
        modi.attrs.push((name.to_string(), format_jsx_attr_val(&arg.value, ctx)));
    }

    // Check if trailing lambda contains `Fallback { ... }` vs normal children
    if let Some(tl) = trailing_lambda {
        let mut fallback_body: Option<&[Stmt]> = None;
        let mut other_stmts = Vec::new();
        for stmt in &tl.body {
            if let Stmt::Expr(Expr::Call { callee, trailing_lambda: Some(fb_tl), .. }) = stmt {
                if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Fallback") {
                    fallback_body = Some(&fb_tl.body);
                    continue;
                }
            }
            other_stmts.push(stmt.clone());
        }

        if let Some(fb_stmts) = fallback_body {
            let fb_lines = lower_stmt_list_to_jsx(fb_stmts, ctx, hooks, 0);
            let fb_joined = fb_lines.iter().map(|s| s.trim()).collect::<Vec<_>>().join("\n");
            modi.attrs.push(("fallback".to_string(), format!("{{{fb_joined}}}")));
        }

        if !other_stmts.is_empty() {
            let mut out = Vec::new();
            let open = format_opening_tag(fn_name, &modi, false);
            out.push(format!("{pad}{open}"));
            out.extend(lower_stmt_list_to_jsx(&other_stmts, ctx, hooks, indent + 2));
            out.push(format!("{pad}</{fn_name}>"));
            return out;
        }
    }

    let open = format_opening_tag(fn_name, &modi, true);
    vec![format!("{pad}{open}")]
}

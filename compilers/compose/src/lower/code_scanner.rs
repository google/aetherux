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

//! Google Code Scanner (`com.google.mlkit.vision.codescanner`): the one-shot system QR
//! scanner Android apps use.
//!
//! ```kotlin
//! val scanner = remember { GmsBarcodeScanning.getClient(context, options) }
//! scanner.startScan()
//!   .addOnSuccessListener { barcode -> open(barcode.rawValue) }
//!   .addOnCanceledListener { /* dismissed */ }
//!   .addOnFailureListener { e -> showCameraFallback = true }
//! ```
//!
//! lowers to the canonical camera continuation chain
//! `Aether.camera.scanQrCode().then((barcode) => ...).catch((e) => ...)`, which the JSX
//! compiler turns into one `SCAN_QR` command (STATE_SEMANTICS.md §19). The success listener is
//! `on_success` (`barcode.rawValue` / `barcode.displayValue` read the scanned string); the cancel
//! and failure listeners split `on_error` on the `"Cancelled"` message.

use crate::ast::{Expr, LambdaExpr, LambdaParam, Stmt};
use crate::expr::ExprLowerContext;
use crate::lower::actions::lower_action_stmt_block;
use crate::lower::state_hooks::ExtractedHooks;

/// The `handle_vars` kind of a remembered `GmsBarcodeScanning.getClient(...)` scanner.
pub const CODE_SCANNER_HANDLE: &str = "code_scanner";

/// The error message a dismissed scanner rejects with.
const CANCELLED: &str = "Cancelled";

/// Whether `expr` is `GmsBarcodeScanning.getClient(...)`.
pub fn is_get_client_call(expr: &Expr) -> bool {
    let Expr::Call { callee, .. } = expr else {
        return false;
    };
    let Expr::Member { target, name, .. } = callee.as_ref() else {
        return false;
    };
    name == "getClient" && matches!(target.as_ref(), Expr::Ident(n, _) if n == "GmsBarcodeScanning")
}

/// The single expression `remember { GmsBarcodeScanning.getClient(...) }` (or a bare
/// `GmsBarcodeScanning.getClient(...)`) evaluates to, if `init` is one.
pub fn is_scanner_init(init: &Expr) -> bool {
    if is_get_client_call(init) {
        return true;
    }
    let Expr::Call { callee, trailing_lambda: Some(tl), .. } = init else {
        return false;
    };
    matches!(callee.as_ref(), Expr::Ident(n, _) if n == "remember" || n == "rememberSaveable")
        && matches!(tl.body.as_slice(), [Stmt::Expr(e)] if is_get_client_call(e))
}

/// One `addOn*Listener { ... }` of the chain.
struct Listener<'a> {
    kind: &'a str,
    lambda: &'a LambdaExpr,
}

/// The listener lambda of `.addOnXListener { ... }` / `.addOnXListener({ ... })`.
fn listener_lambda<'a>(
    args: &'a [crate::ast::CallArg],
    trailing: Option<&'a LambdaExpr>,
) -> Option<&'a LambdaExpr> {
    if let Some(tl) = trailing {
        return Some(tl);
    }
    match args {
        [arg] => match &arg.value {
            Expr::Lambda(l) => Some(l),
            _ => None,
        },
        _ => None,
    }
}

/// Whether `recv` is a code scanner: a remembered `GmsBarcodeScanning.getClient(...)` handle or
/// the `getClient(...)` call itself.
fn is_scanner_receiver(recv: &Expr, hooks: &ExtractedHooks) -> bool {
    match recv {
        Expr::Ident(name, _) => {
            hooks.handle_vars.get(name).is_some_and(|(kind, _)| kind == CODE_SCANNER_HANDLE)
        }
        other => is_get_client_call(other),
    }
}

fn single_param(lambda: &LambdaExpr) -> String {
    match lambda.params.first() {
        Some(LambdaParam::Single(name)) => name.clone(),
        _ => "it".to_string(),
    }
}

/// Lowers a listener body with its parameter bound as a local.
fn lower_listener_body(
    lambda: &LambdaExpr,
    param: &str,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> String {
    let mut local = ctx.clone();
    local.local_vars.insert(param.to_string());
    lower_action_stmt_block(&lambda.body, &local, hooks).join("; ")
}

/// Rewrites the success parameter's `Barcode` reads (`p.rawValue`, `p?.rawValue`,
/// `p.displayValue`, `p!!.rawValue`) to the scanned string `p`.
fn read_barcode_value(js: &str, param: &str) -> String {
    let mut out = js.to_string();
    for field in ["rawValue", "displayValue"] {
        for sep in ["!.", "?.", "."] {
            out = out.replace(&format!("{param}{sep}{field}"), param);
        }
    }
    out
}

/// `scanner.startScan().addOnSuccessListener { ... }.addOnCanceledListener { ... }
/// .addOnFailureListener { ... }` (listeners in any order, each optional) -> the
/// `Aether.camera.scanQrCode()` continuation chain, or `None` when `expr` is not one.
pub fn lower_scan_chain(
    expr: &Expr,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> Option<String> {
    let mut listeners: Vec<Listener<'_>> = Vec::new();
    let mut cur = expr;
    loop {
        let Expr::Call { callee, args, trailing_lambda, .. } = cur else {
            return None;
        };
        let Expr::Member { target, name, .. } = callee.as_ref() else {
            return None;
        };
        match name.as_str() {
            "addOnSuccessListener" | "addOnCanceledListener" | "addOnFailureListener" => {
                let lambda = listener_lambda(args, trailing_lambda.as_deref())?;
                listeners.push(Listener { kind: name.as_str(), lambda });
                cur = target.as_ref();
            }
            "startScan" if args.is_empty() && trailing_lambda.is_none() => {
                if !is_scanner_receiver(target, hooks) {
                    return None;
                }
                break;
            }
            _ => return None,
        }
    }
    listeners.reverse();

    let mut js = "Aether.camera.scanQrCode()".to_string();
    if let Some(success) = listeners.iter().find(|l| l.kind == "addOnSuccessListener") {
        let param = single_param(success.lambda);
        let body = read_barcode_value(&lower_listener_body(success.lambda, &param, ctx, hooks), &param);
        js.push_str(&format!(".then(({param}: string) => {{ {body}; }})"));
    }
    let cancel = listeners.iter().find(|l| l.kind == "addOnCanceledListener");
    let failure = listeners.iter().find(|l| l.kind == "addOnFailureListener");
    if cancel.is_some() || failure.is_some() {
        let err = failure.map(|f| single_param(f.lambda)).unwrap_or_else(|| "__aeScanError".to_string());
        let msg = format!("{err}?.message");
        let cancel_js = cancel
            .map(|c| lower_listener_body(c.lambda, &err, ctx, hooks))
            .filter(|s| !s.trim().is_empty());
        let failure_js = failure
            .map(|f| lower_listener_body(f.lambda, &err, ctx, hooks))
            .filter(|s| !s.trim().is_empty());
        let body = match (cancel_js, failure_js) {
            (Some(c), Some(f)) => {
                format!("if ({msg} === '{CANCELLED}') {{ {c}; }} else {{ {f}; }}")
            }
            (Some(c), None) => format!("if ({msg} === '{CANCELLED}') {{ {c}; }}"),
            (None, Some(f)) => format!("if ({msg} !== '{CANCELLED}') {{ {f}; }}"),
            (None, None) => String::new(),
        };
        js.push_str(&format!(".catch(({err}: any) => {{ {body}; }})"));
    }
    Some(js)
}

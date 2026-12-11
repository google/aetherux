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

//! QR code scanning in SwiftUI, in the two shapes SwiftUI apps write it.
//!
//! 1. `CodeScannerView` (the API of the widely used CodeScanner package), presented in a sheet:
//!
//!    ```swift
//!    .sheet(isPresented: $isScanning) {
//!      CodeScannerView(codeTypes: [.qr], simulatedData: "https://example.com") { result in
//!        isScanning = false
//!        switch result {
//!        case .success(let scan): open(scan.string)
//!        case .failure(let error): showFallback = true
//!        }
//!      }
//!    }
//!    ```
//!
//! 2. A `UIViewControllerRepresentable` wrapping VisionKit's `DataScannerViewController`, whose
//!    coordinator writes `barcode.payloadStringValue` to a parent `@Binding` from
//!    `dataScanner(_:didAdd:allItems:)` or `dataScanner(_:didTapOn:)`, presented in a sheet.
//!
//! Either sheet is a one-shot scan: setting its `isPresented:` binding to `true` lowers to the
//! canonical camera continuation chain `Aether.camera.scanQrCode().then(...).catch(...)`, which
//! the JSX compiler turns into one `SCAN_QR` command (STATE_SEMANTICS.md §19) presenting the
//! platform's system scanner. A dismissal (`"Cancelled"`) runs nothing, as dismissing the sheet
//! does in SwiftUI. A `CodeScannerView` placed directly in a layout, or with a continuous
//! `scanMode`, is a live viewfinder: a `<CameraView>` whose `onBarcodeScanned` runs the success
//! arm.

use std::collections::BTreeMap;

use crate::ast::{CallArg, ClosureExpr, ClosureParam, ConditionItem, Expr, Stmt, StructDecl, SwitchPattern, TopDecl};
use crate::expr::{quote_js_string, ExprLowerContext};
use crate::lower::actions::lower_action_stmt_block_with_mode;
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::styles::find_arg;

/// The error message a dismissed scanner rejects with.
const CANCELLED: &str = "Cancelled";
/// The error message of a device with no usable camera or scanner.
const UNAVAILABLE: &str = "CameraUnavailable";
/// The error message of a denied camera permission.
const PERMISSION_DENIED: &str = "PermissionDenied";
/// The JS identifier the continuation chain binds the rejection to.
const ERR: &str = "__aeScanError";

/// A one-shot scanner sheet, keyed in [`ExprLowerContext::code_scanner_sheets`] by the state
/// variable its `isPresented:` binding writes.
#[derive(Clone, Debug)]
pub enum ScannerSheet {
    /// `CodeScannerView(...) { result in ... }`.
    CodeScanner { args: Vec<CallArg>, completion: ClosureExpr },
    /// A `DataScannerViewController` wrapper and the call site's binding arguments.
    DataScanner { wrapper: DataScannerWrapper, call_args: Vec<CallArg> },
}

/// What a `DataScannerViewController` wrapper's coordinator does with a recognized barcode.
#[derive(Clone, Debug)]
pub struct DataScannerWrapper {
    /// The wrapper's `@Binding` properties, in declaration order.
    pub bindings: Vec<String>,
    /// `parent.<binding> = <value>` writes from the delegate callback, in order: `None` is the
    /// scanned payload, `Some(expr)` any other value.
    pub writes: Vec<(String, Option<Expr>)>,
}

fn callee_name(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Call { callee, .. } => match callee.as_ref() {
            Expr::Ident(n, _) => Some(n.as_str()),
            _ => None,
        },
        _ => None,
    }
}

/// `CodeScannerView(args) { completion }` (or `completion:` as an argument), if `expr` is one.
pub fn code_scanner_call(expr: &Expr) -> Option<(&[CallArg], &ClosureExpr)> {
    let Expr::Call { callee, args, trailing_closure, .. } = expr else {
        return None;
    };
    if !matches!(callee.as_ref(), Expr::Ident(n, _) if n == "CodeScannerView") {
        return None;
    }
    completion_closure(args, trailing_closure.as_deref()).map(|c| (args.as_slice(), c))
}

/// The completion of `CodeScannerView(args) { ... }` or `CodeScannerView(..., completion: { ... })`.
pub fn completion_closure<'a>(
    args: &'a [CallArg],
    trailing_closure: Option<&'a ClosureExpr>,
) -> Option<&'a ClosureExpr> {
    if let Some(tc) = trailing_closure {
        return Some(tc);
    }
    match find_arg(args, "completion", None) {
        Some(Expr::Closure(c)) => Some(c),
        _ => None,
    }
}

/// Whether `args` scan once (`scanMode:` absent or `.once`): the system scanner's mode.
pub fn is_one_shot(args: &[CallArg]) -> bool {
    match find_arg(args, "scanMode", None) {
        None => true,
        Some(Expr::LeadingDot { name, .. }) => name == "once",
        Some(Expr::Member { name, .. }) => name == "once",
        Some(_) => false,
    }
}

/// The state variable a presentation's `isPresented: $x` binding writes.
fn presented_state(args: &[CallArg]) -> Option<String> {
    let Expr::Binding { target, .. } = find_arg(args, "isPresented", Some(0))? else {
        return None;
    };
    match target.as_ref() {
        Expr::Ident(n, _) => Some(n.clone()),
        Expr::Member { target: t, name, .. } if matches!(t.as_ref(), Expr::SelfRef(_)) => {
            Some(name.clone())
        }
        _ => None,
    }
}

/// The scanner a `.sheet` / `.fullScreenCover` body presents, when the body is only a
/// one-shot `CodeScannerView` or a `DataScannerViewController` wrapper.
pub fn sheet_scanner(
    body: &[Stmt],
    wrappers: &BTreeMap<String, DataScannerWrapper>,
) -> Option<ScannerSheet> {
    let [Stmt::Expr(expr)] = body else {
        return None;
    };
    let (base, steps) = crate::lower::modifiers::split_view_and_modifiers(expr);
    if !steps.iter().all(|s| matches!(s.name, "ignoresSafeArea" | "edgesIgnoringSafeArea")) {
        return None;
    }
    if let Some((args, completion)) = code_scanner_call(base) {
        return is_one_shot(args).then(|| ScannerSheet::CodeScanner {
            args: args.to_vec(),
            completion: completion.clone(),
        });
    }
    let name = callee_name(base)?;
    let wrapper = wrappers.get(name)?;
    let Expr::Call { args, .. } = base else {
        return None;
    };
    Some(ScannerSheet::DataScanner { wrapper: wrapper.clone(), call_args: args.clone() })
}

/// Visits every expression reachable from `stmts`, calling `f` on each call with modifiers.
pub(crate) fn walk_stmts(stmts: &[Stmt], f: &mut dyn FnMut(&Expr)) {
    for s in stmts {
        match s {
            Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => walk_expr(e, f),
            Stmt::If { then_branch, else_branch, .. } => {
                walk_stmts(then_branch, f);
                walk_stmts(else_branch, f);
            }
            Stmt::Switch { cases, .. } => cases.iter().for_each(|c| walk_stmts(&c.body, f)),
            Stmt::For { body, .. }
            | Stmt::While { body, .. }
            | Stmt::RepeatWhile { body, .. }
            | Stmt::Defer { body, .. } => walk_stmts(body, f),
            Stmt::Guard { else_branch, .. } => walk_stmts(else_branch, f),
            Stmt::DoCatch { do_body, catch_clauses, .. } => {
                walk_stmts(do_body, f);
                for (_, c) in catch_clauses {
                    walk_stmts(c, f);
                }
            }
            Stmt::LocalFunc(func) => walk_stmts(&func.body, f),
            Stmt::Assign { value, .. } => walk_expr(value, f),
            Stmt::Prop(p) => {
                if let Some(init) = &p.init {
                    walk_expr(init, f);
                }
                if let Some(g) = &p.getter {
                    walk_stmts(g, f);
                }
            }
            _ => {}
        }
    }
}

fn walk_expr(expr: &Expr, f: &mut dyn FnMut(&Expr)) {
    f(expr);
    match expr {
        Expr::Call { callee, args, trailing_closure, additional_trailing_closures, .. } => {
            walk_expr(callee, f);
            for a in args {
                walk_expr(&a.value, f);
            }
            if let Some(tc) = trailing_closure {
                walk_stmts(&tc.body, f);
            }
            for (_, c) in additional_trailing_closures {
                walk_stmts(&c.body, f);
            }
        }
        Expr::Member { target, .. } => walk_expr(target, f),
        Expr::Try { expr, .. } | Expr::Await { expr, .. } => walk_expr(expr, f),
        Expr::Closure(c) => walk_stmts(&c.body, f),
        Expr::Ternary { then_expr, else_expr, .. } => {
            walk_expr(then_expr, f);
            walk_expr(else_expr, f);
        }
        Expr::IfExpr { then_branch, else_branch, .. } => {
            walk_stmts(then_branch, f);
            walk_stmts(else_branch, f);
        }
        _ => {}
    }
}

/// Every one-shot scanner sheet in `view`, keyed by the state its `isPresented:` binding writes.
pub fn collect_sheets(
    view: &StructDecl,
    wrappers: &BTreeMap<String, DataScannerWrapper>,
) -> BTreeMap<String, ScannerSheet> {
    let mut out = BTreeMap::new();
    let mut visit = |expr: &Expr| {
        let Expr::Call { callee, args, trailing_closure: Some(tc), .. } = expr else {
            return;
        };
        let Expr::Member { name, .. } = callee.as_ref() else {
            return;
        };
        if !matches!(name.as_str(), "sheet" | "fullScreenCover") {
            return;
        }
        if let (Some(state), Some(scanner)) =
            (presented_state(args), sheet_scanner(&tc.body, wrappers))
        {
            out.insert(state, scanner);
        }
    };
    for p in &view.properties {
        if let Some(g) = &p.getter {
            walk_stmts(g, &mut visit);
        }
    }
    for m in &view.methods {
        walk_stmts(&m.body, &mut visit);
    }
    out
}

/// Whether `expr` calls `DataScannerViewController(recognizedDataTypes: ...)`.
fn constructs_data_scanner(stmts: &[Stmt]) -> bool {
    let mut found = false;
    walk_stmts(stmts, &mut |e| {
        if callee_name(e) == Some("DataScannerViewController") {
            found = true;
        }
    });
    found
}

/// `parent.x = value` (or `self.parent.x = value`) -> `("x", value)`.
fn parent_write(stmt: &Stmt) -> Option<(String, &Expr)> {
    let Stmt::Assign { target: Expr::Member { target, name, .. }, value, .. } = stmt else {
        return None;
    };
    let is_parent = match target.as_ref() {
        Expr::Ident(n, _) => n == "parent",
        Expr::Member { target: t, name: n, .. } => {
            n == "parent" && matches!(t.as_ref(), Expr::SelfRef(_))
        }
        _ => false,
    };
    is_parent.then(|| (name.clone(), value))
}

/// Whether `expr` reads the recognized barcode's string (`b.payloadStringValue`, or a variable
/// bound from it).
fn is_payload(expr: &Expr, payload_vars: &[String]) -> bool {
    match expr {
        Expr::Member { name, .. } => name == "payloadStringValue",
        Expr::Ident(n, _) => payload_vars.iter().any(|p| p == n),
        Expr::Binary { left, .. } => is_payload(left, payload_vars),
        Expr::Unary { expr, .. } => is_payload(expr, payload_vars),
        _ => false,
    }
}

/// Collects the coordinator delegate's `parent.x = ...` writes, through `if let` / `if case`
/// / `switch` / `for` bodies.
fn collect_parent_writes(
    stmts: &[Stmt],
    payload_vars: &mut Vec<String>,
    out: &mut Vec<(String, Option<Expr>)>,
) {
    for s in stmts {
        if let Some((prop, value)) = parent_write(s) {
            let v = (!is_payload(value, payload_vars)).then(|| value.clone());
            out.push((prop, v));
            continue;
        }
        match s {
            Stmt::Prop(p) => {
                if p.init.as_ref().is_some_and(|i| is_payload(i, payload_vars)) {
                    payload_vars.push(p.name.clone());
                }
            }
            Stmt::If { conditions, then_branch, else_branch, .. } => {
                for c in conditions {
                    if let ConditionItem::Let { name, value: Some(v), .. } = c {
                        if is_payload(v, payload_vars) {
                            payload_vars.push(name.clone());
                        }
                    }
                }
                collect_parent_writes(then_branch, payload_vars, out);
                collect_parent_writes(else_branch, payload_vars, out);
            }
            Stmt::Guard { conditions, .. } => {
                for c in conditions {
                    if let ConditionItem::Let { name, value: Some(v), .. } = c {
                        if is_payload(v, payload_vars) {
                            payload_vars.push(name.clone());
                        }
                    }
                }
            }
            Stmt::Switch { cases, .. } => {
                for c in cases {
                    collect_parent_writes(&c.body, payload_vars, out);
                }
            }
            Stmt::For { body, .. } => collect_parent_writes(body, payload_vars, out),
            _ => {}
        }
    }
}

/// Every `UIViewControllerRepresentable` in `decls` that wraps `DataScannerViewController` and
/// writes a recognized barcode's payload to a parent `@Binding`, keyed by its name.
/// Whether `s` is a `UIViewControllerRepresentable` that wraps VisionKit's
/// `DataScannerViewController`; these lower to the system scanner instead of interop.
pub fn is_data_scanner_wrapper(s: &StructDecl) -> bool {
    s.conformances.iter().any(|c| c == "UIViewControllerRepresentable")
        && s.methods.iter().any(|m| m.name == "makeUIViewController" && constructs_data_scanner(&m.body))
}

pub fn collect_data_scanner_wrappers(decls: &[TopDecl]) -> BTreeMap<String, DataScannerWrapper> {
    let mut out = BTreeMap::new();
    for d in decls {
        let TopDecl::Struct(s) = d else {
            continue;
        };
        if !is_data_scanner_wrapper(s) {
            continue;
        }
        let bindings: Vec<String> = s
            .properties
            .iter()
            .filter(|p| p.attributes.iter().any(|a| a.name == "Binding"))
            .map(|p| p.name.clone())
            .collect();
        let mut writes = Vec::new();
        for nested in &s.nested_types {
            let TopDecl::Struct(coord) = nested else {
                continue;
            };
            for m in coord.methods.iter().filter(|m| m.name == "dataScanner") {
                let mut payload_vars = Vec::new();
                let mut w = Vec::new();
                collect_parent_writes(&m.body, &mut payload_vars, &mut w);
                if w.iter().any(|(_, v)| v.is_none()) {
                    writes = w;
                    break;
                }
            }
        }
        if writes.iter().any(|(_, v)| v.is_none()) {
            out.insert(s.name.clone(), DataScannerWrapper { bindings, writes });
        }
    }
    out
}

/// The state variable a binding argument (`$x` / `$self.x`) projects.
fn binding_state(expr: &Expr) -> Option<&str> {
    let Expr::Binding { target, .. } = expr else {
        return None;
    };
    match target.as_ref() {
        Expr::Ident(n, _) => Some(n.as_str()),
        Expr::Member { target: t, name, .. } if matches!(t.as_ref(), Expr::SelfRef(_)) => {
            Some(name.as_str())
        }
        _ => None,
    }
}

fn completion_param(c: &ClosureExpr) -> String {
    match c.params.first() {
        Some(ClosureParam::Single { name, .. }) => name.clone(),
        _ => "result".to_string(),
    }
}

/// The `case` of a `switch result` arm: `("success" | "failure", bound name, ScanError case)`.
fn arm_case(pattern: &SwitchPattern) -> Option<(String, Option<String>, Option<String>)> {
    match pattern {
        SwitchPattern::EnumCase { case_name, bindings, .. } => {
            let first = bindings.first().map(|(_, n)| n.as_str());
            match first.and_then(|n| n.strip_prefix('.')) {
                Some(error_case) => Some((case_name.clone(), None, Some(error_case.to_string()))),
                None => Some((case_name.clone(), first.map(str::to_string), None)),
            }
        }
        SwitchPattern::ValueBinding { inner, .. } => arm_case(inner),
        SwitchPattern::Expr(Expr::LeadingDot { name, .. }) => Some((name.clone(), None, None)),
        SwitchPattern::Expr(Expr::Call { callee, args, .. }) => {
            let Expr::LeadingDot { name, .. } = callee.as_ref() else {
                return None;
            };
            let inner = args.first().and_then(|a| match &a.value {
                Expr::LeadingDot { name, .. } => Some(name.clone()),
                Expr::Call { callee, .. } => match callee.as_ref() {
                    Expr::LeadingDot { name, .. } => Some(name.clone()),
                    _ => None,
                },
                _ => None,
            });
            Some((name.clone(), None, inner))
        }
        _ => None,
    }
}

/// The runtime error message a `ScanError` case stands for.
fn scan_error_message(case: &str) -> Option<&'static str> {
    match case {
        "permissionDenied" => Some(PERMISSION_DENIED),
        "badInput" => Some(UNAVAILABLE),
        _ => None,
    }
}

/// A split `CodeScannerView` completion body.
#[derive(Default)]
struct Completion {
    pre: Vec<Stmt>,
    post: Vec<Stmt>,
    success: Option<(String, Vec<Stmt>)>,
    /// `(ScanError message or None for any other, body)`.
    failures: Vec<(Option<&'static str>, Vec<Stmt>)>,
}

fn split_completion(c: &ClosureExpr) -> Completion {
    let result = completion_param(c);
    let mut out = Completion::default();
    let mut seen_switch = false;
    for s in &c.body {
        let subject_is_result = |e: &Expr| matches!(e, Expr::Ident(n, _) if *n == result);
        match s {
            Stmt::Switch { subject, cases, .. } if !seen_switch && subject_is_result(subject) => {
                seen_switch = true;
                for case in cases {
                    if case.is_default {
                        out.failures.push((None, case.body.clone()));
                        continue;
                    }
                    for (pat, _) in &case.items {
                        let Some((kind, bound, error_case)) = arm_case(pat) else {
                            continue;
                        };
                        if kind == "success" {
                            out.success = Some((bound.unwrap_or_else(|| "scan".to_string()), case.body.clone()));
                        } else if kind == "failure" {
                            let msg = error_case.as_deref().and_then(scan_error_message);
                            let specific = error_case.is_some();
                            if specific && msg.is_none() {
                                out.failures.push((None, case.body.clone()));
                            } else {
                                out.failures.push((msg, case.body.clone()));
                            }
                        }
                    }
                }
            }
            Stmt::If { conditions, then_branch, else_branch, .. }
                if !seen_switch
                    && matches!(conditions.as_slice(), [ConditionItem::Case { value, .. }] if subject_is_result(value)) =>
            {
                seen_switch = true;
                if let [ConditionItem::Case { pattern, .. }] = conditions.as_slice() {
                    if let Some((kind, bound, _)) = arm_case(pattern) {
                        if kind == "success" {
                            out.success = Some((bound.unwrap_or_else(|| "scan".to_string()), then_branch.clone()));
                            if !else_branch.is_empty() {
                                out.failures.push((None, else_branch.clone()));
                            }
                        } else {
                            out.failures.push((None, then_branch.clone()));
                        }
                    }
                }
            }
            other if seen_switch => out.post.push(other.clone()),
            other => out.pre.push(other.clone()),
        }
    }
    out
}

fn lower_block(stmts: &[Stmt], ctx: &ExprLowerContext, hooks: &ExtractedHooks) -> String {
    lower_action_stmt_block_with_mode(stmts, ctx, hooks, false).join("; ")
}

/// Rewrites `ScanResult` reads on `scan` (`scan.string`, `scan.type`) in lowered JS.
fn read_scan_result(js: &str, scan: &str) -> String {
    js.replace(&format!("{scan}.string"), scan).replace(&format!("{scan}.type"), "'qr'")
}

/// `if (msg === A) { .. } else if (msg === B) { .. } else { .. }` over `(message, body)` arms.
fn dispatch_errors(arms: &[(Option<&str>, String)]) -> String {
    let msg = format!("{ERR}?.message");
    let specific: Vec<_> = arms.iter().filter(|(m, _)| m.is_some()).collect();
    let general: Vec<_> = arms.iter().filter(|(m, _)| m.is_none()).collect();
    let mut js = String::new();
    for (i, (m, body)) in specific.iter().enumerate() {
        let kw = if i == 0 { "if" } else { " else if" };
        js.push_str(&format!("{kw} ({msg} === {}) {{ {body}; }}", quote_js_string(m.unwrap())));
    }
    if let Some((_, body)) = general.first() {
        if js.is_empty() {
            js.push_str(body);
        } else {
            js.push_str(&format!(" else {{ {body}; }}"));
        }
    }
    js
}

/// Lowers setting a scanner sheet's `isPresented:` state to `true`: the one-shot scan.
/// `fallback` is the `else` branch of an enclosing `DataScannerViewController.isSupported`
/// check, run when the device has no scanner.
pub fn lower_trigger(
    sheet: &ScannerSheet,
    fallback: Option<&[Stmt]>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> String {
    let mut js = "Aether.camera.scanQrCode()".to_string();
    let mut error_arms: Vec<(Option<&str>, String)> = Vec::new();
    if let Some(fb) = fallback {
        error_arms.push((Some(UNAVAILABLE), lower_block(fb, ctx, hooks)));
    }
    match sheet {
        ScannerSheet::CodeScanner { args, completion } => {
            let parts = split_completion(completion);
            let mut c_ctx = ctx.clone();
            c_ctx.local_vars.insert(completion_param(completion));
            let pre = lower_block(&parts.pre, &c_ctx, hooks);
            let post = lower_block(&parts.post, &c_ctx, hooks);
            let wrap = |body: String| {
                [pre.as_str(), body.as_str(), post.as_str()]
                    .iter()
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            };
            let haptic = !matches!(find_arg(args, "shouldVibrateOnSuccess", None), Some(Expr::BoolLit(false, _)));
            let (scan, success_body) = parts.success.clone().unwrap_or_else(|| ("scan".to_string(), Vec::new()));
            let mut s_ctx = c_ctx.clone();
            s_ctx.local_vars.insert(scan.clone());
            let mut success_js = read_scan_result(&lower_block(&success_body, &s_ctx, hooks), &scan);
            if haptic {
                success_js = if success_js.trim().is_empty() {
                    "Aether.haptics('success')".to_string()
                } else {
                    format!("Aether.haptics('success'); {success_js}")
                };
            }
            js.push_str(&format!(".then(({scan}: string) => {{ {}; }})", wrap(success_js)));
            for (m, body) in &parts.failures {
                error_arms.push((*m, wrap(lower_block(body, &c_ctx, hooks))));
            }
        }
        ScannerSheet::DataScanner { wrapper, call_args } => {
            let mut sets = Vec::new();
            for (prop, value) in &wrapper.writes {
                let idx = wrapper.bindings.iter().position(|b| b == prop);
                let arg = call_args
                    .iter()
                    .find(|a| a.label.as_deref() == Some(prop.as_str()))
                    .or_else(|| idx.and_then(|i| call_args.get(i)));
                let Some(state) = arg.and_then(|a| binding_state(&a.value)) else {
                    continue;
                };
                let v = match value {
                    None => "__aeScan".to_string(),
                    Some(e) => ctx.lower_expr(e),
                };
                sets.push(format!("{}({v})", hooks.setter_for(state)));
            }
            js.push_str(&format!(".then((__aeScan: string) => {{ {}; }})", sets.join("; ")));
        }
    }
    let arms: Vec<_> = error_arms.into_iter().filter(|(_, b)| !b.trim().is_empty()).collect();
    if !arms.is_empty() {
        let dispatch = dispatch_errors(&arms);
        js.push_str(&format!(
            ".catch(({ERR}: any) => {{ if ({ERR}?.message !== '{CANCELLED}') {{ {dispatch}; }} }})"
        ));
    }
    js
}

/// The scanner sheet `x = true` / `self.x = true` / `x.toggle()` presents, if `stmt` is one.
pub fn trigger_of<'a>(stmt: &Stmt, ctx: &'a ExprLowerContext) -> Option<&'a ScannerSheet> {
    let state_name = |e: &Expr| -> Option<String> {
        match e {
            Expr::Ident(n, _) => Some(n.clone()),
            Expr::Member { target, name, .. } if matches!(target.as_ref(), Expr::SelfRef(_)) => {
                Some(name.clone())
            }
            _ => None,
        }
    };
    let name = match stmt {
        Stmt::Assign { target, value: Expr::BoolLit(true, _), .. } => state_name(target)?,
        Stmt::Expr(Expr::Call { callee, args, .. }) if args.is_empty() => {
            let Expr::Member { target, name, .. } = callee.as_ref() else {
                return None;
            };
            if name != "toggle" {
                return None;
            }
            state_name(target)?
        }
        _ => return None,
    };
    if ctx.local_vars.contains(&name) {
        return None;
    }
    ctx.code_scanner_sheets.get(&name)
}

/// Whether `conditions` is VisionKit's availability check
/// (`DataScannerViewController.isSupported && DataScannerViewController.isAvailable`).
pub fn is_availability_check(conditions: &[ConditionItem]) -> bool {
    fn mentions(e: &Expr) -> bool {
        match e {
            Expr::Member { target, name, .. } => {
                matches!(name.as_str(), "isSupported" | "isAvailable")
                    && matches!(target.as_ref(), Expr::Ident(n, _) if n == "DataScannerViewController")
            }
            Expr::Binary { left, right, .. } => mentions(left) && mentions(right),
            _ => false,
        }
    }
    !conditions.is_empty()
        && conditions.iter().all(|c| matches!(c, ConditionItem::Bool(e) if mentions(e)))
}

/// `if DataScannerViewController.isSupported && .isAvailable { ...x = true... } else { B }`:
/// the scan, with `B` run when the device has no scanner.
pub fn lower_availability_if(
    stmt: &Stmt,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> Option<Vec<String>> {
    let Stmt::If { conditions, then_branch, else_branch, .. } = stmt else {
        return None;
    };
    if !is_availability_check(conditions) {
        return None;
    }
    let mut out = Vec::new();
    let mut triggered = false;
    for s in then_branch {
        if let Some(sheet) = trigger_of(s, ctx) {
            out.push(lower_trigger(sheet, Some(else_branch), ctx, hooks));
            triggered = true;
        } else {
            out.extend(lower_action_stmt_block_with_mode(std::slice::from_ref(s), ctx, hooks, false));
        }
    }
    triggered.then_some(out)
}

/// A `CodeScannerView` placed in a layout (or with a continuous `scanMode`): a live
/// viewfinder whose `onBarcodeScanned` runs the completion's success arm.
pub fn lower_viewfinder(
    args: &[CallArg],
    completion: &ClosureExpr,
    view_mods: crate::lower::modifiers::LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let mut view_mods = view_mods;
    let parts = split_completion(completion);
    let (scan, success_body) = parts.success.unwrap_or_else(|| ("scan".to_string(), Vec::new()));
    let mut s_ctx = ctx.clone();
    s_ctx.local_vars.insert(completion_param(completion));
    s_ctx.local_vars.insert(scan.clone());
    let mut body: Vec<String> = Vec::new();
    for js in [lower_block(&parts.pre, &s_ctx, hooks), lower_block(&success_body, &s_ctx, hooks), lower_block(&parts.post, &s_ctx, hooks)] {
        if !js.trim().is_empty() {
            body.push(js);
        }
    }
    let body = body.join("; ").replace(&format!("{scan}.string"), &format!("{scan}.data")).replace(&format!("{scan}.type"), "'qr'");
    let _ = args;
    view_mods.inner.attrs.push(("facing".to_string(), "\"back\"".to_string()));
    view_mods
        .inner
        .attrs
        .push(("onBarcodeScanned".to_string(), format!("{{({scan}: any) => {{ {body}; }}}}")));
    let pad = " ".repeat(indent);
    let open = crate::lower::components::format_opening_tag("CameraView", &view_mods.inner, true);
    crate::lower::modifiers::wrap_with_outer_layers(
        vec![format!("{pad}{open}")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

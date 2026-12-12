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

//! Swift `Expr` -> canonical TSX/JS expression lowerer for `aether_swift_compiler`.

pub mod comprehensions;
pub mod const_fold;
pub mod i18n;
pub mod methods;

use crate::ast::{
    BinOp, ClosureExpr, ConditionItem, Expr, FuncDecl, PropDecl, Stmt, StringPart, SwitchCase,
    SwitchPattern, UnaryOp,
};
use crate::expr::comprehensions::{
    lower_closure_expr_body, lower_closure_to_arrow, try_lower_comprehension,
};
use crate::expr::const_fold::{
    eval_const_float, eval_static_int_range_with_ctx, fold_swift_rgb_color,
};
use crate::expr::i18n::{try_lower_i18n_receiver_call, try_lower_i18n_top_call};
use crate::expr::methods::{
    format_obj_key, try_lower_member_property, try_lower_receiver_method, try_lower_top_call,
};
use crate::lower::styles::try_lower_theme_expr;
use std::collections::{BTreeMap, BTreeSet};

/// Metadata for a declared Swift `enum` (`enum Filter: String, CaseIterable`).
#[derive(Clone, Debug, Default)]
pub struct EnumModelInfo {
    /// `(case_name, lowered_js_value)` pairs in declaration order.
    pub cases: Vec<(String, String)>,
}

/// Same-struct or same-file `@ViewBuilder` helper (computed `var x: some View` or `@ViewBuilder
/// func`).
#[derive(Clone, Debug)]
pub enum ViewHelperDecl {
    ComputedProp(PropDecl),
    Func(FuncDecl),
}

/// Lexical context for lowering Swift expressions into canonical TSX/JS expressions.
#[derive(Clone, Debug, Default)]
pub struct ExprLowerContext {
    pub aliases: BTreeMap<String, String>,
    pub local_vars: BTreeSet<String>,
    pub list_vars: BTreeSet<String>,
    pub dict_vars: BTreeSet<String>,
    pub int_vars: BTreeSet<String>,
    /// Variables known to hold a `String` (declared `String` or initialized with one).
    pub string_vars: BTreeSet<String>,
    /// Value-type `struct` property names declared as `String` (`CatalogProduct.status`).
    pub struct_string_fields: BTreeSet<String>,
    /// Value-type `struct` property names declared with a non-`String` type (`TodoItem.done`).
    pub struct_non_string_fields: BTreeSet<String>,
    /// Value-type `struct` models (`TodoItem` -> `[("id", None), ("done", Some("false"))]`).
    pub struct_models: BTreeMap<String, Vec<(String, Option<String>)>>,
    /// Declared `enum` models (`TodoFilter` -> `[("all", "'All'"), ...]`).
    pub enum_models: BTreeMap<String, EnumModelInfo>,
    /// Unambiguous leading-dot enum case values (`.all` -> `'All'`, `.dark` -> `'dark'`).
    pub leading_dot_cases: BTreeMap<String, String>,
    /// Computed getters on model `struct`/`enum` types (`prop_name -> (field_names,
    /// getter_stmts)`).
    pub model_getters: BTreeMap<String, (Vec<String>, Vec<Stmt>)>,
    /// Methods on model `struct`/`enum` types (`method_name -> (field_names, FuncDecl)`).
    pub model_methods: BTreeMap<String, (Vec<String>, FuncDecl)>,
    /// Maps `useQuery` variable name -> query id.
    pub query_vars: BTreeMap<String, String>,
    /// Maps `useEntitySet` variable name -> entity set id.
    pub entity_set_vars: BTreeMap<String, String>,
    /// Maps `camelCase` modifier method name -> `kebab-case` CSS class from `global.css`.
    pub css_modifier_classes: BTreeMap<String, String>,
    /// Maps `extension View` helper method name -> `FuncDecl`.
    pub view_extensions: BTreeMap<String, FuncDecl>,
    /// Maps variable name -> AST `Expr` for constant/alias resolution.
    pub expr_aliases: BTreeMap<String, Expr>,
    /// Same-struct or same-file `@ViewBuilder` helpers available for call-site/ident inlining.
    pub view_helpers: BTreeMap<String, ViewHelperDecl>,
    /// Pure or stateful non-View `func` helpers available for call-site lowering or hoisting.
    pub helper_funcs: BTreeMap<String, FuncDecl>,
    /// Custom `struct MyShape: Shape` declarations available for inline SVG path lowering.
    pub shape_structs: BTreeMap<String, crate::ast::StructDecl>,
    /// Bound `@ViewBuilder () -> Content` or `() -> Void` closure arguments when inlining a
    /// helper.
    pub slot_closures: BTreeMap<String, (ClosureExpr, Box<ExprLowerContext>)>,
    /// Parameter names (and `@Binding` flags) of workspace `View` components.
    pub component_params: BTreeMap<String, Vec<(String, Option<String>, bool)>>,
    /// Non-`@ViewBuilder` closure parameter names (`action`, `onTap`, etc.) on workspace `View`
    /// components so trailing action closures (`QuickActionButton(...) { ... }`) bind as props.
    pub component_action_params: BTreeMap<String, Vec<String>>,
    /// `@Binding` property names in the current child `View` struct (`isOn` -> `isOn` +
    /// `onIsOnChange`).
    pub binding_props: BTreeSet<String>,
    /// Top-level derived `const <name> = ...` bindings in the active screen component.
    pub top_level_derived_vars: BTreeSet<String>,
    /// Active helper inlining stack to prevent unbounded recursion.
    pub inline_stack: Vec<String>,
    /// `ForEach($items) { $item in ... }` element bindings: `item -> (items, "__idx")`, so
    /// `$item.done` / `item.done = x` write back into the `@State` collection.
    pub element_bindings: BTreeMap<String, (String, String)>,
    /// Tight fixed container height in `pt` propagated to direct single-line `Text` children.
    pub tight_container_height: Option<f64>,
    /// Tight line-height scale factor (`0.75..1.25`) propagated to direct `Text` children.
    pub tight_line_height_scale: Option<f64>,
    /// Container height in `pt` propagated from an enclosing framed `ZStack` or stack so child
    /// `Canvas` / `GeometryReader` views inherit their container's height when unframed.
    pub container_height: Option<f64>,
    /// Whether the direct parent container is a `<ZStack>`.
    pub parent_is_zstack: bool,
    /// Workspace `View` component names whose `body` expands to full width (`width: '100%'`).
    pub full_width_components: BTreeSet<String>,
    /// `@Screen(title: ...)` title string when lowering an entry screen.
    pub screen_title: Option<String>,
    /// The `View` struct being lowered: `Name.member` inside it reads its own static member, as
    /// `Self.member` does (`@State var cells = Board.initialGrid()`).
    pub self_type: Option<String>,
    /// App vector icon configuration (`icons` in `aether_app_config.json`).
    pub icons_config: aether_common::icons_config::IconsConfig,
    /// One-shot QR scanner sheets in the `View` being lowered, keyed by the state their
    /// `isPresented:` binding writes (`lower/code_scanner.rs`).
    pub code_scanner_sheets: BTreeMap<String, crate::lower::code_scanner::ScannerSheet>,
    /// The `@State` variables `withAnimation { ... }` blocks in the `View` being lowered write,
    /// with each block's animation (`lower/motion.rs`): views whose modifiers read one animate
    /// with it, as SwiftUI animates every change the block makes.
    pub with_animation_states: BTreeMap<String, crate::lower::motion::Motion>,
    /// Inside an `if` whose condition reads a `with_animation_states` state: that block's
    /// animation, which times the branch's `.transition` (SwiftUI's default `.opacity`).
    pub with_animation_branch: Option<crate::lower::motion::Motion>,
    /// `UIViewControllerRepresentable`s wrapping VisionKit's `DataScannerViewController`.
    pub data_scanner_wrappers: BTreeMap<String, crate::lower::code_scanner::DataScannerWrapper>,
}

impl ExprLowerContext {
    /// Whether `name` names the enclosing type: `Self`, or the `View` struct being lowered.
    pub fn is_self_type(&self, name: &str) -> bool {
        name == "Self" || self.self_type.as_deref() == Some(name)
    }

    pub fn new() -> Self {
        let mut ctx = Self::default();
        ctx.leading_dot_cases.insert("dark".to_string(), "'dark'".to_string());
        ctx.leading_dot_cases.insert("light".to_string(), "'light'".to_string());
        ctx
    }

    pub fn resolve_expr<'a>(&'a self, mut expr: &'a Expr) -> &'a Expr {
        for _ in 0..16 {
            match expr {
                Expr::Ident(name, _) => {
                    if !self.local_vars.contains(name) || self.top_level_derived_vars.contains(name)
                    {
                        if let Some(target) = self.expr_aliases.get(name) {
                            expr = target;
                            continue;
                        }
                    }
                }
                Expr::Member { target, name, optional_chain: false, .. } => {
                    if let Expr::Ident(root, _) = target.as_ref() {
                        if let Some(aliased) = self.expr_aliases.get(&format!("{root}.{name}")) {
                            expr = aliased;
                            continue;
                        }
                    } else if let Expr::Member {
                        target: inner_root,
                        name: mid,
                        optional_chain: false,
                        ..
                    } = target.as_ref()
                    {
                        if let Expr::Ident(root, _) = inner_root.as_ref() {
                            if let Some(aliased) =
                                self.expr_aliases.get(&format!("{root}.{mid}.{name}"))
                            {
                                expr = aliased;
                                continue;
                            }
                        }
                    }
                }
                _ => {}
            }
            break;
        }
        expr
    }

    pub fn is_list_expr(&self, expr: &Expr) -> bool {
        let resolved = self.resolve_expr(expr);
        match resolved {
            Expr::ArrayLit(_, _) => true,
            Expr::Ident(name, _) => self.list_vars.contains(name),
            Expr::Member { target, name, .. } if matches!(target.as_ref(), Expr::SelfRef(_)) => {
                self.list_vars.contains(name)
            }
            Expr::Member { target, name, .. } => {
                if matches!(name.as_str(), "indices" | "allCases") {
                    return true;
                }
                if matches!(name.as_str(), "keys" | "values") && self.is_dict_expr(target) {
                    return true;
                }
                false
            }
            Expr::Call { callee, .. } => match callee.as_ref() {
                Expr::Ident(n, _) => matches!(n.as_str(), "Array" | "Set" | "stride" | "zip"),
                Expr::Member { target, name, .. } => match name.as_str() {
                    "prefix" | "suffix" | "dropFirst" | "dropLast" | "reversed" => {
                        self.is_list_expr(target)
                    }
                    "filter" | "map" | "compactMap" | "flatMap" | "sorted" | "enumerated"
                    | "components" | "split" => true,
                    _ => false,
                },
                _ => false,
            },
            Expr::Binary { op: BinOp::ClosedRange | BinOp::HalfOpenRange, .. } => true,
            Expr::Binary { op: BinOp::Add, left, .. } => self.is_list_expr(left),
            _ => false,
        }
    }

    pub fn is_dict_expr(&self, expr: &Expr) -> bool {
        let resolved = self.resolve_expr(expr);
        match resolved {
            Expr::DictLit(_, _) => true,
            Expr::Ident(name, _) => self.dict_vars.contains(name),
            Expr::Member { target, name, .. } if matches!(target.as_ref(), Expr::SelfRef(_)) => {
                self.dict_vars.contains(name)
            }
            Expr::Call { callee, .. } => {
                matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Dictionary")
            }
            _ => false,
        }
    }

    pub fn is_int_expr(&self, expr: &Expr) -> bool {
        let resolved = self.resolve_expr(expr);
        match resolved {
            Expr::IntLit(_, _) => true,
            Expr::Ident(name, _) => self.int_vars.contains(name),
            Expr::Member { target, name, .. } if matches!(target.as_ref(), Expr::SelfRef(_)) => {
                self.int_vars.contains(name)
            }
            Expr::Unary { op: UnaryOp::Neg | UnaryOp::Pos, expr: inner, .. } => {
                self.is_int_expr(inner)
            }
            Expr::Member { name, .. } if name == "count" => true,
            Expr::Call { callee, args, .. } => match callee.as_ref() {
                Expr::Ident(n, _) => match n.as_str() {
                    "Int" | "Int64" | "Int32" => true,
                    "abs" | "min" | "max" => {
                        !args.is_empty() && args.iter().all(|a| self.is_int_expr(&a.value))
                    }
                    _ => false,
                },
                Expr::Member { name, .. } => {
                    matches!(name.as_str(), "firstIndex" | "lastIndex")
                }
                _ => false,
            },
            Expr::Binary {
                op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem,
                left,
                right,
                ..
            } => self.is_int_expr(left) && self.is_int_expr(right),
            _ => false,
        }
    }

    /// `s` when `expr` is `s.isEmpty` on a value known to be a `String`.
    fn string_is_empty_target<'e>(&self, expr: &'e Expr) -> Option<&'e Expr> {
        match expr {
            Expr::Member { target, name, optional_chain: false, .. }
                if name == "isEmpty" && self.is_definitely_string(target) =>
            {
                Some(target.as_ref())
            }
            _ => None,
        }
    }

    /// `(target, pattern)` when `expr` is `target.range(of: "pattern", options:
    /// .regularExpression)`.
    fn regex_range_target_and_pattern<'e>(&self, expr: &'e Expr) -> Option<(&'e Expr, &'e str)> {
        let Expr::Call { callee, args, .. } = expr else {
            return None;
        };
        let Expr::Member { target, name, optional_chain: false, .. } = callee.as_ref() else {
            return None;
        };
        if name != "range" || args.is_empty() {
            return None;
        }
        let is_regex = args.iter().any(|a| {
            a.label.as_deref() == Some("options")
                && matches!(&a.value, Expr::LeadingDot { name, .. } if name == "regularExpression")
        });
        if let (true, Expr::StringLit(pat, _)) = (is_regex, &args[0].value) {
            Some((target.as_ref(), pat.as_str()))
        } else {
            None
        }
    }

    pub fn is_definitely_string(&self, expr: &Expr) -> bool {
        let resolved = self.resolve_expr(expr);
        match resolved {
            Expr::StringLit(_, _) | Expr::StringTemplate(_, _) => true,
            Expr::Ident(name, _) => self.string_vars.contains(name),
            Expr::Member { target, name, optional_chain: false, .. } => {
                (matches!(target.as_ref(), Expr::SelfRef(_)) && self.string_vars.contains(name))
                    || (self.struct_string_fields.contains(name)
                        && !self.struct_non_string_fields.contains(name))
            }
            Expr::Binary { op: BinOp::Add, left, right, .. } => {
                self.is_definitely_string(left) || self.is_definitely_string(right)
            }
            Expr::Binary { op: BinOp::NilCoalesce, right, .. } => self.is_definitely_string(right),
            Expr::Ternary { then_expr, else_expr, .. } => {
                self.is_definitely_string(then_expr) && self.is_definitely_string(else_expr)
            }
            Expr::Call { callee, .. } => match callee.as_ref() {
                Expr::Ident(n, _) => matches!(n.as_str(), "String" | "NSLocalizedString" | "t"),
                Expr::Member { name, .. } => matches!(
                    name.as_str(),
                    "lowercased"
                        | "uppercased"
                        | "trimmingCharacters"
                        | "trimmed"
                        | "replacingOccurrences"
                        | "joined"
                        | "formatted"
                ),
                _ => false,
            },
            _ => false,
        }
    }

    /// Lowers a slice of `ConditionItem`s (`if a > 0, let x = opt`) into a JS boolean expression.
    pub fn lower_conditions(&self, conditions: &[ConditionItem]) -> String {
        if conditions.is_empty() {
            return "true".to_string();
        }
        let mut parts = Vec::new();
        let mut running_ctx = self.clone();
        for item in conditions {
            match item {
                ConditionItem::Bool(e) => {
                    parts.push(running_ctx.lower_expr(e));
                }
                ConditionItem::Let { name, value, .. } => {
                    let rhs = value
                        .as_ref()
                        .map(|v| running_ctx.lower_expr(v))
                        .unwrap_or_else(|| running_ctx.resolve_ident_js(name));
                    parts.push(format!("({rhs} != null)"));
                    running_ctx.local_vars.remove(name);
                    running_ctx.aliases.insert(name.clone(), rhs);
                }
                ConditionItem::Case { pattern, value, .. } => {
                    let subj = running_ctx.lower_expr(value);
                    parts.push(running_ctx.lower_switch_pattern_cond(&subj, pattern));
                }
                ConditionItem::Available { .. } => {
                    parts.push("true".to_string());
                }
            }
        }
        if parts.len() == 1 {
            parts.into_iter().next().unwrap()
        } else {
            format!("({})", parts.join(" && "))
        }
    }

    /// Binds `if let x = opt` / `if let x` aliases into `target_ctx` for the `then` branch!
    pub fn bind_let_conditions(&self, conditions: &[ConditionItem], target_ctx: &mut Self) {
        for item in conditions {
            if let ConditionItem::Let { name, value, .. } = item {
                let rhs = value
                    .as_ref()
                    .map(|v| target_ctx.lower_expr(v))
                    .unwrap_or_else(|| target_ctx.resolve_ident_js(name));
                target_ctx.local_vars.remove(name);
                target_ctx.aliases.insert(name.clone(), rhs);
                if let Some(v) = value {
                    if self.is_int_expr(v) {
                        target_ctx.int_vars.insert(name.clone());
                    }
                    if self.is_list_expr(v) {
                        target_ctx.list_vars.insert(name.clone());
                    }
                    target_ctx.expr_aliases.insert(name.clone(), v.clone());
                }
            }
        }
    }

    /// Rewrites `item...` (a `ForEach($items) { $item in }` element binding) into
    /// `items[__idx]...` so binding writes and mutations target the `@State` collection.
    pub fn rewrite_element_binding(&self, expr: &Expr) -> Option<Expr> {
        if self.element_bindings.is_empty() {
            return None;
        }
        match expr {
            Expr::Binding { target, .. } => self.rewrite_element_binding(target),
            Expr::Ident(name, span) => {
                let (coll, idx) = self.element_bindings.get(name)?;
                Some(Expr::Subscript {
                    target: Box::new(Expr::Ident(coll.clone(), *span)),
                    optional_chain: false,
                    args: vec![crate::ast::CallArg {
                        label: None,
                        value: Expr::Ident(idx.clone(), *span),
                        span: *span,
                    }],
                    span: *span,
                })
            }
            Expr::Member { target, optional_chain, name, span } => Some(Expr::Member {
                target: Box::new(self.rewrite_element_binding(target)?),
                optional_chain: *optional_chain,
                name: name.clone(),
                span: *span,
            }),
            _ => None,
        }
    }

    pub fn resolve_ident_js(&self, name: &str) -> String {
        if !self.local_vars.contains(name) {
            if let Some(mapped) = self.aliases.get(name) {
                return mapped.clone();
            }
        }
        js_safe_ident(name)
    }

    pub fn lower_switch_pattern_cond(&self, subj_js: &str, pat: &SwitchPattern) -> String {
        match pat {
            SwitchPattern::Wildcard(_) => "true".to_string(),
            SwitchPattern::Expr(e) => self.lower_expr_pattern_cond(subj_js, e),
            SwitchPattern::EnumCase { type_prefix, case_name, .. } => {
                let rhs = if let Some(tp) = type_prefix {
                    self.enum_models
                        .get(tp)
                        .and_then(|em| em.cases.iter().find(|(c, _)| c == case_name))
                        .map(|(_, v)| v.clone())
                        .unwrap_or_else(|| quote_js_string(case_name))
                } else {
                    self.leading_dot_cases
                        .get(case_name)
                        .cloned()
                        .unwrap_or_else(|| quote_js_string(case_name))
                };
                format!("({subj_js} === {rhs})")
            }
            SwitchPattern::ValueBinding { inner, .. } => {
                self.lower_switch_pattern_cond(subj_js, inner)
            }
            SwitchPattern::IsType { .. } => "true".to_string(),
        }
    }

    /// Lowers an expression pattern (`5`, `1...9`, `90...`, `..<0`, `(0, _)`) into a JS condition.
    fn lower_expr_pattern_cond(&self, subj_js: &str, e: &Expr) -> String {
        match e {
            Expr::Binary { op: BinOp::ClosedRange, left, right, .. } => {
                let lo = self.lower_expr(left);
                let hi = self.lower_expr(right);
                format!("({subj_js} >= {lo} && {subj_js} <= {hi})")
            }
            Expr::Binary { op: BinOp::HalfOpenRange, left, right, .. } => {
                let lo = self.lower_expr(left);
                let hi = self.lower_expr(right);
                format!("({subj_js} >= {lo} && {subj_js} < {hi})")
            }
            Expr::Unary { op: UnaryOp::PostfixRangeFrom, expr: lo, .. } => {
                format!("({subj_js} >= {})", self.lower_expr(lo))
            }
            Expr::Unary { op: UnaryOp::PrefixRangeTo, expr: hi, .. } => {
                format!("({subj_js} <= {})", self.lower_expr(hi))
            }
            Expr::Unary { op: UnaryOp::PrefixRangeUntil, expr: hi, .. } => {
                format!("({subj_js} < {})", self.lower_expr(hi))
            }
            // `switch (a, b) { case (0, _): ... }`
            Expr::Tuple(elems, _) if !elems.is_empty() => {
                let parts: Vec<String> = elems
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, el))| !matches!(el, Expr::Ident(n, _) if n == "_"))
                    .map(|(i, (_, el))| {
                        self.lower_expr_pattern_cond(&format!("({subj_js})[{i}]"), el)
                    })
                    .collect();
                if parts.is_empty() {
                    "true".to_string()
                } else {
                    format!("({})", parts.join(" && "))
                }
            }
            _ => {
                let rhs = self.lower_expr(e);
                format!("({subj_js} === {rhs})")
            }
        }
    }

    /// Lowers any Swift `Expr` into a valid TSX/JS expression string.
    pub fn lower_expr(&self, expr: &Expr) -> String {
        match expr {
            Expr::IntLit(v, _) => v.to_string(),
            Expr::FloatLit(v, _) => format_float(*v),
            Expr::BoolLit(b, _) => b.to_string(),
            Expr::NilLit(_) => "null".to_string(),
            Expr::StringLit(s, _) => quote_js_string(s),
            Expr::StringTemplate(parts, _) => {
                let mut out = String::from("`");
                for part in parts {
                    match part {
                        StringPart::Literal(lit) => {
                            for ch in lit.chars() {
                                match ch {
                                    '`' => out.push_str("\\`"),
                                    '\\' => out.push_str("\\\\"),
                                    '$' => out.push_str("\\$"),
                                    other => out.push(other),
                                }
                            }
                        }
                        StringPart::Interpolation(sub) => {
                            out.push_str("${");
                            out.push_str(&self.lower_expr(sub));
                            out.push('}');
                        }
                    }
                }
                out.push('`');
                out
            }
            Expr::ArrayLit(items, _) => {
                let elems: Vec<String> = items.iter().map(|e| self.lower_expr(e)).collect();
                format!("[{}]", elems.join(", "))
            }
            Expr::DictLit(pairs, _) => {
                let entries: Vec<String> = pairs
                    .iter()
                    .map(|(k, v)| {
                        let key_str = match k {
                            Expr::StringLit(s, _) => format_obj_key(s),
                            other => format!("[{}]", self.lower_expr(other)),
                        };
                        format!("{key_str}: {}", self.lower_expr(v))
                    })
                    .collect();
                format!("{{{}}}", entries.join(", "))
            }
            Expr::Tuple(elems, _) => {
                if elems.is_empty() {
                    "null".to_string()
                } else if elems.iter().all(|(lbl, _)| lbl.is_some()) {
                    // Labeled tuple `(done: false, count: 1)` -> object literal `{done: false,
                    // count: 1}`!
                    let fields: Vec<String> = elems
                        .iter()
                        .map(|(lbl, v)| {
                            format!(
                                "{}: {}",
                                format_obj_key(lbl.as_deref().unwrap()),
                                self.lower_expr(v)
                            )
                        })
                        .collect();
                    format!("{{{}}}", fields.join(", "))
                } else {
                    let items: Vec<String> =
                        elems.iter().map(|(_, v)| self.lower_expr(v)).collect();
                    format!("[{}]", items.join(", "))
                }
            }
            Expr::Ident(name, _) => self.resolve_ident_js(name),
            Expr::SelfRef(_) => {
                self.aliases.get("self").cloned().unwrap_or_else(|| "this".to_string())
            }
            Expr::Binding { target, .. } => self.lower_expr(target),
            Expr::ClosureShorthand(idx, _) => {
                let name = format!("__p{idx}");
                // A setter closure inlined into a handler binds `$0` to the handler's value.
                self.aliases.get(&name).cloned().unwrap_or(name)
            }
            Expr::LeadingDot { name, .. } => {
                if name == "pi" {
                    return "Math.PI".to_string();
                }
                if name == "infinity" {
                    return "Infinity".to_string();
                }
                if let Some(mapped) = self.leading_dot_cases.get(name) {
                    return mapped.clone();
                }
                if let Some(c) = crate::lower::styles::try_lower_color_expr_with_ctx(expr, self) {
                    return quote_js_string(&c);
                }
                quote_js_string(name)
            }
            Expr::KeyPath { path, .. } => {
                if path.len() == 1 && path[0] == "self" {
                    "(x: any) => x".to_string()
                } else {
                    format!("(x: any) => x.{}", path.join("."))
                }
            }
            Expr::MacroCall { name, args, .. } => {
                if name == "colorLiteral" {
                    let r = find_arg_float(args, "red").unwrap_or(0.0);
                    let g = find_arg_float(args, "green").unwrap_or(0.0);
                    let b = find_arg_float(args, "blue").unwrap_or(0.0);
                    let a = find_arg_float(args, "alpha");
                    return quote_js_string(&fold_swift_rgb_color(r, g, b, a));
                }
                "null".to_string()
            }
            Expr::Unary { op, expr: inner, .. } => {
                // `!s.isEmpty` on a string -> `s !== ''`.
                if matches!(op, UnaryOp::Not) {
                    if let Some(s) = self.string_is_empty_target(inner) {
                        return format!("({} !== '')", self.lower_expr(s));
                    }
                }
                let inner_js = self.lower_expr(inner);
                match op {
                    UnaryOp::Neg => format!("-({inner_js})"),
                    UnaryOp::Pos => format!("+({inner_js})"),
                    UnaryOp::Not => format!("!({inner_js})"),
                    UnaryOp::BitNot => format!("~({inner_js})"),
                    UnaryOp::InOut | UnaryOp::ForceUnwrap | UnaryOp::OptionalChain => inner_js,
                    UnaryOp::PrefixRangeTo
                    | UnaryOp::PrefixRangeUntil
                    | UnaryOp::PostfixRangeFrom => inner_js,
                }
            }
            Expr::Binary { op, left, right, .. } => {
                // Static range fold `[0, 1, 2, ...]`
                if matches!(op, BinOp::ClosedRange | BinOp::HalfOpenRange) {
                    if let Some(vals) = eval_static_int_range_with_ctx(expr, self) {
                        let s: Vec<String> = vals.into_iter().map(|v| v.to_string()).collect();
                        return format!("[{}]", s.join(", "));
                    }
                    let l = self.lower_expr(left);
                    let r = self.lower_expr(right);
                    return if *op == BinOp::ClosedRange {
                        format!(
                            "Array.from({{length: Math.max(0, ({r}) - ({l}) + 1)}}, (_, __i) => ({l}) + __i)"
                        )
                    } else {
                        format!(
                            "Array.from({{length: Math.max(0, ({r}) - ({l}))}}, (_, __i) => ({l}) + __i)"
                        )
                    };
                }

                // Array concatenation `arr1 + arr2`
                if *op == BinOp::Add && (self.is_list_expr(left) || self.is_list_expr(right)) {
                    let l = self.lower_expr(left);
                    let r = self.lower_expr(right);
                    return format!("[...{l}, ...{r}]");
                }

                // Integer division `a / b` -> `Math.trunc(a / b)`
                if *op == BinOp::Div && self.is_int_expr(left) && self.is_int_expr(right) {
                    let l = self.lower_expr(left);
                    let r = self.lower_expr(right);
                    return format!("Math.trunc({l} / {r})");
                }

                let l = self.lower_expr(left);
                let r = self.lower_expr(right);
                if *op == BinOp::Mul
                    && ((l == "(Date.now() / 1000)" && (r == "1000" || r == "1000.0"))
                        || (r == "(Date.now() / 1000)" && (l == "1000" || l == "1000.0")))
                {
                    return "Date.now()".to_string();
                }
                let js_op = match op {
                    BinOp::Add => "+",
                    BinOp::Sub => "-",
                    BinOp::Mul => "*",
                    BinOp::Div => "/",
                    BinOp::Rem => "%",
                    BinOp::Eq | BinOp::RefEq => "===",
                    BinOp::NotEq | BinOp::RefNotEq => "!==",
                    BinOp::Lt => "<",
                    BinOp::LtEq => "<=",
                    BinOp::Gt => ">",
                    BinOp::GtEq => ">=",
                    BinOp::And => "&&",
                    BinOp::Or => "||",
                    BinOp::NilCoalesce => {
                        if matches!(left.as_ref(), Expr::Member { optional_chain: true, .. })
                            && self.is_definitely_string(right)
                        {
                            "||"
                        } else {
                            "??"
                        }
                    }
                    BinOp::BitAnd => "&",
                    BinOp::BitOr => "|",
                    BinOp::BitXor => "^",
                    BinOp::Shl => "<<",
                    BinOp::Shr => ">>",
                    BinOp::ClosedRange | BinOp::HalfOpenRange => unreachable!(),
                };
                // `s.range(of: pat, options: .regularExpression) == nil` -> `(!/pat/.test(s))`
                if matches!(op, BinOp::Eq | BinOp::NotEq) {
                    let non_nil = if matches!(right.as_ref(), Expr::NilLit(_)) {
                        Some(left.as_ref())
                    } else if matches!(left.as_ref(), Expr::NilLit(_)) {
                        Some(right.as_ref())
                    } else {
                        None
                    };
                    if let Some(target_expr) = non_nil {
                        if let Some((recv_expr, pat)) =
                            self.regex_range_target_and_pattern(target_expr)
                        {
                            let recv_js = self.lower_expr(recv_expr);
                            let escaped = pat.replace('/', "\\/");
                            return if matches!(op, BinOp::Eq) {
                                format!("(!/{escaped}/.test({recv_js}))")
                            } else {
                                format!("(/{escaped}/.test({recv_js}))")
                            };
                        }
                    } else if self.is_list_expr(left) || self.is_list_expr(right) {
                        let l = self.lower_expr(left);
                        let r = self.lower_expr(right);
                        return if matches!(op, BinOp::Eq) {
                            format!("(JSON.stringify({l}) === JSON.stringify({r}))")
                        } else {
                            format!("(JSON.stringify({l}) !== JSON.stringify({r}))")
                        };
                    }
                }
                // Special case `x === null` vs `x == null` in Swift `x == nil`
                if matches!(op, BinOp::Eq)
                    && (matches!(right.as_ref(), Expr::NilLit(_))
                        || matches!(left.as_ref(), Expr::NilLit(_)))
                {
                    return format!("({l} == null)");
                }
                if matches!(op, BinOp::NotEq)
                    && (matches!(right.as_ref(), Expr::NilLit(_))
                        || matches!(left.as_ref(), Expr::NilLit(_)))
                {
                    return format!("({l} != null)");
                }
                format!("({l} {js_op} {r})")
            }
            Expr::Ternary { cond, then_expr, else_expr, .. } => {
                // `s.isEmpty ? b : s` / `!s.isEmpty ? s : b` on a string -> `s || b` (JS `||`
                // falls back exactly when the string is empty).
                let negated = match cond.as_ref() {
                    Expr::Unary { op: UnaryOp::Not, expr: inner, .. } => Some(inner.as_ref()),
                    _ => None,
                };
                let (test, kept, fallback) = match negated {
                    Some(inner) => (inner, then_expr.as_ref(), else_expr.as_ref()),
                    None => (cond.as_ref(), else_expr.as_ref(), then_expr.as_ref()),
                };
                if let Some(s) = self.string_is_empty_target(test) {
                    let s_js = self.lower_expr(s);
                    if s_js == self.lower_expr(kept) {
                        return format!("({s_js} || {})", self.lower_expr(fallback));
                    }
                }
                let c = self.lower_expr(cond);
                let t = self.lower_expr(then_expr);
                let e = self.lower_expr(else_expr);
                format!("({c} ? {t} : {e})")
            }
            Expr::IsType { expr: inner, type_name, .. } => {
                let v = self.lower_expr(inner);
                match type_name.as_str() {
                    "String" => format!("(typeof {v} === 'string')"),
                    "Int" | "Double" | "Float" | "CGFloat" => format!("(typeof {v} === 'number')"),
                    "Bool" => format!("(typeof {v} === 'boolean')"),
                    _ => "true".to_string(),
                }
            }
            Expr::TypeCast { expr: inner, .. }
            | Expr::Try { expr: inner, .. }
            | Expr::Await { expr: inner, .. } => self.lower_expr(inner),
            Expr::Member { target, optional_chain, name, span } => {
                // `self.x` inside a view is the plain `x`; inside model getters/methods field names
                // are aliased to `recv.x`. Either way, resolving `x` as an identifier is correct
                // (and avoids treating a stored `count` field as `Array.count`).
                if matches!(target.as_ref(), Expr::SelfRef(_)) && !*optional_chain {
                    return self.lower_expr(&Expr::Ident(name.clone(), *span));
                }
                if let Some(theme) = try_lower_theme_expr(expr) {
                    return quote_js_string(&theme);
                }
                if let Some(col) = crate::lower::styles::try_lower_color_expr_with_ctx(expr, self) {
                    return quote_js_string(&col);
                }
                if let Expr::Ident(t_ident, _) = target.as_ref() {
                    if let Some(aliased) = self.aliases.get(&format!("{t_ident}.{name}")) {
                        return aliased.clone();
                    }
                    // `Self.constant` -> the enclosing type's static (emitted as a local `const`).
                    if self.is_self_type(t_ident) {
                        let is_known_local =
                            self.local_vars.contains(name) || self.aliases.contains_key(name);
                        if !is_known_local {
                            if let Some(aliased) = self
                                .aliases
                                .iter()
                                .find(|(k, _)| k.split_once('.').is_some_and(|(_, p)| p == name))
                                .map(|(_, v)| v.clone())
                            {
                                return aliased;
                            }
                        }
                        return self.lower_expr(&Expr::Ident(name.clone(), *span));
                    }
                }
                if let Expr::Member { target: root, name: mid, .. } = target.as_ref() {
                    // Three-part aliases (`value.translation.width` in a `DragGesture`).
                    if let Expr::Ident(root_ident, _) = root.as_ref() {
                        if let Some(aliased) =
                            self.aliases.get(&format!("{root_ident}.{mid}.{name}"))
                        {
                            return aliased.clone();
                        }
                    }
                }
                if let Some(prop_js) =
                    try_lower_member_property(target, *optional_chain, name, self)
                {
                    return prop_js;
                }
                // Tuple numeric access `pair.0` -> `pair[0]` when `target` isn't a labeled object
                let recv = self.lower_expr(target);
                if name.chars().all(|c| c.is_ascii_digit()) {
                    if *optional_chain {
                        return format!("{recv}?.[{name}]");
                    }
                    return format!("{recv}[{name}]");
                }
                let dot = if *optional_chain { "?." } else { "." };
                format!("{recv}{dot}{name}")
            }
            Expr::Subscript { target, optional_chain, args, .. } => {
                let recv = self.lower_expr(target);
                let Some(first) = args.first() else {
                    return recv;
                };
                // Range slice `items[1..<4]` or `items[1...]`
                match &first.value {
                    Expr::Binary { op: BinOp::HalfOpenRange, left, right, .. } => {
                        let lo = self.lower_expr(left);
                        let hi = self.lower_expr(right);
                        return format!("{recv}.slice({lo}, {hi})");
                    }
                    Expr::Binary { op: BinOp::ClosedRange, left, right, .. } => {
                        let lo = self.lower_expr(left);
                        let hi = self.lower_expr(right);
                        return format!("{recv}.slice({lo}, ({hi}) + 1)");
                    }
                    Expr::Unary { op: UnaryOp::PostfixRangeFrom, expr: lo_e, .. } => {
                        let lo = self.lower_expr(lo_e);
                        return format!("{recv}.slice({lo})");
                    }
                    Expr::Unary { op: UnaryOp::PrefixRangeUntil, expr: hi_e, .. } => {
                        let hi = self.lower_expr(hi_e);
                        return format!("{recv}.slice(0, {hi})");
                    }
                    Expr::Unary { op: UnaryOp::PrefixRangeTo, expr: hi_e, .. } => {
                        let hi = self.lower_expr(hi_e);
                        return format!("{recv}.slice(0, ({hi}) + 1)");
                    }
                    _ => {}
                }
                let idx = self.lower_expr(&first.value);
                if let Some(def_arg) = args.iter().find(|a| a.label.as_deref() == Some("default")) {
                    let def_js = self.lower_expr(&def_arg.value);
                    return format!("({recv}[{idx}] ?? {def_js})");
                }
                if *optional_chain {
                    format!("{recv}?.[{idx}]")
                } else {
                    format!("{recv}[{idx}]")
                }
            }
            Expr::Call { callee, args, trailing_closure, .. } => {
                if let Some(col) = crate::lower::styles::try_lower_color_expr_with_ctx(expr, self) {
                    return quote_js_string(&col);
                }
                match callee.as_ref() {
                    Expr::Ident(fn_name, _) => {
                        if let Some(i18n_js) = try_lower_i18n_top_call(fn_name, args, self) {
                            return i18n_js;
                        }
                        if let Some(std_js) = try_lower_top_call(fn_name, args, self) {
                            return std_js;
                        }
                        let lowered_args: Vec<String> =
                            args.iter().map(|a| self.lower_expr(&a.value)).collect();
                        let fn_resolved = self.resolve_ident_js(fn_name);
                        format!("{fn_resolved}({})", lowered_args.join(", "))
                    }
                    Expr::Member { target, optional_chain, name, .. } => {
                        if let Some(comp_js) = try_lower_comprehension(
                            target,
                            name,
                            args,
                            trailing_closure.as_deref(),
                            self,
                        ) {
                            return comp_js;
                        }
                        if let Some(i18n_js) =
                            try_lower_i18n_receiver_call(target, name, args, self)
                        {
                            return i18n_js;
                        }
                        if let Some(m_js) =
                            try_lower_receiver_method(target, *optional_chain, name, args, self)
                        {
                            return m_js;
                        }
                        if matches!(target.as_ref(), Expr::Ident(t, _) if t == "Aether")
                            && args.iter().any(|a| a.label.is_some())
                        {
                            return self.lower_aether_api_call(name, args);
                        }
                        if let Expr::Ident(t, _) = target.as_ref() {
                            if self.is_self_type(t) && self.helper_funcs.contains_key(name) {
                                let lowered_args: Vec<String> =
                                    args.iter().map(|a| self.lower_expr(&a.value)).collect();
                                let fn_resolved = self.resolve_ident_js(name);
                                return format!("{fn_resolved}({})", lowered_args.join(", "));
                            }
                            let static_helper = format!("{t}_{name}");
                            if self.helper_funcs.contains_key(&static_helper) {
                                let lowered_args: Vec<String> =
                                    args.iter().map(|a| self.lower_expr(&a.value)).collect();
                                return format!(
                                    "{}({})",
                                    js_safe_ident(&static_helper),
                                    lowered_args.join(", ")
                                );
                            }
                        }
                        let recv = self.lower_expr(target);
                        let dot = if *optional_chain { "?." } else { "." };
                        let lowered_args: Vec<String> =
                            args.iter().map(|a| self.lower_expr(&a.value)).collect();
                        format!("{recv}{dot}{name}({})", lowered_args.join(", "))
                    }
                    Expr::LeadingDot { name, .. } => {
                        if args.is_empty() {
                            quote_js_string(name)
                        } else {
                            self.lower_expr(&args[0].value)
                        }
                    }
                    other => {
                        let c_js = self.lower_expr(other);
                        let lowered_args: Vec<String> =
                            args.iter().map(|a| self.lower_expr(&a.value)).collect();
                        format!("({c_js})({})", lowered_args.join(", "))
                    }
                }
            }
            Expr::Closure(cl) => lower_closure_to_arrow(cl, 0, self),
            Expr::IfExpr { conditions, then_branch, else_branch, .. } => {
                let cond_js = self.lower_conditions(conditions);
                let mut then_ctx = self.clone();
                self.bind_let_conditions(conditions, &mut then_ctx);
                let t_js = lower_closure_expr_body(then_branch, &then_ctx);
                let e_js = if else_branch.is_empty() {
                    "null".to_string()
                } else {
                    lower_closure_expr_body(else_branch, self)
                };
                format!("({cond_js} ? {t_js} : {e_js})")
            }
            Expr::SwitchExpr { subject, cases, .. } => self.lower_switch_expr_cases(subject, cases),
        }
    }

    /// `Aether.<api>(positional..., label: value...)`: Swift argument labels become the API's
    /// options object. `dispatchAction(url, params, stateUpdate, rangePatch, options)` and
    /// `serverAction(url, params, options)` take a `params:`/`body:` label in their second slot.
    fn lower_aether_api_call(&self, name: &str, args: &[crate::ast::CallArg]) -> String {
        let options_slot = match name {
            "dispatchAction" => Some(4),
            "serverAction" => Some(2),
            _ => None,
        };
        let Some(options_slot) = options_slot else {
            let lowered = crate::lower::actions::lower_args_with_options_bag(args, self);
            return format!("Aether.{name}({})", lowered.join(", "));
        };
        let mut slots: Vec<String> =
            args.iter().filter(|a| a.label.is_none()).map(|a| self.lower_expr(&a.value)).collect();
        let mut opts = Vec::new();
        for a in args {
            match a.label.as_deref() {
                None => {}
                Some("params" | "body") => {
                    while slots.len() < 2 {
                        slots.push("undefined".to_string());
                    }
                    slots[1] = self.lower_expr(&a.value);
                }
                Some(l) => opts.push(format!("{l}: {}", self.lower_expr(&a.value))),
            }
        }
        if !opts.is_empty() {
            while slots.len() < options_slot {
                slots.push("undefined".to_string());
            }
            slots.truncate(options_slot);
            slots.push(format!("{{{}}}", opts.join(", ")));
        }
        format!("Aether.{name}({})", slots.join(", "))
    }

    pub fn lower_switch_expr_cases(&self, subject: &Expr, cases: &[SwitchCase]) -> String {
        let subj_js = self.lower_expr(subject);
        let mut fallback = "null".to_string();
        let mut branches = Vec::new();
        for c in cases {
            let body_js = lower_closure_expr_body(&c.body, self);
            if c.is_default {
                fallback = body_js;
                continue;
            }
            let conds: Vec<String> = c
                .items
                .iter()
                .map(|(pat, guard)| {
                    let p_cond = self.lower_switch_pattern_cond(&subj_js, pat);
                    if let Some(g) = guard {
                        format!("({p_cond} && ({}))", self.lower_expr(g))
                    } else {
                        p_cond
                    }
                })
                .collect();
            let combined = if conds.len() == 1 {
                conds[0].clone()
            } else {
                format!("({})", conds.join(" || "))
            };
            branches.push((combined, body_js));
        }
        let mut acc = fallback;
        for (cond_s, val_s) in branches.into_iter().rev() {
            acc = format!("({cond_s} ? {val_s} : {acc})");
        }
        acc
    }
}

fn find_arg_float(args: &[crate::ast::CallArg], label: &str) -> Option<f64> {
    args.iter().find(|a| a.label.as_deref() == Some(label)).and_then(|a| eval_const_float(&a.value))
}

/// Formats an `f64` cleanly without trailing `.0` when integral.
/// JS reserved words (including strict-mode / module reserved names) that are legal Swift
/// identifiers (or backtick-escaped ones like `` `default` ``) but cannot be JS bindings.
const JS_RESERVED_IDENTS: &[&str] = &[
    "arguments",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "eval",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "function",
    "if",
    "implements",
    "import",
    "in",
    "instanceof",
    "interface",
    "let",
    "new",
    "null",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "with",
    "yield",
];

/// Returns `name`, or `name_` when `name` is a JS reserved word (`new` -> `new_`).
pub fn js_safe_ident(name: &str) -> String {
    if JS_RESERVED_IDENTS.contains(&name) {
        format!("{name}_")
    } else {
        name.to_string()
    }
}

pub fn format_float(v: f64) -> String {
    if v.is_nan() {
        return "NaN".to_string();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity".to_string() } else { "-Infinity".to_string() };
    }
    if v.fract() == 0.0 && v.abs() < 1e15 {
        return format!("{}", v as i64);
    }
    // Rust's `{}` prints the shortest string that round-trips, so author-written literals such as
    // `3.14159` or `0.00001` stay exact. Only arithmetic noise from constant folding
    // (`0.1 + 0.2` -> `0.30000000000000004`) is trimmed, by rounding to 10 fractional digits.
    let shortest = format!("{v}");
    let frac_digits = shortest.split_once('.').map_or(0, |(_, f)| f.len());
    if frac_digits <= 10 || shortest.contains('e') {
        return shortest;
    }
    let rounded = (v * 1e10).round() / 1e10;
    if rounded == 0.0 && v != 0.0 {
        return shortest;
    }
    format!("{rounded}")
}

/// Quotes `s` as a valid single-quoted JS string literal (`'...'`).
pub fn quote_js_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        match ch {
            '\'' => out.push_str("\\'"),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('\'');
    out
}

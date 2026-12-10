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

//! Kotlin `Expr` -> canonical TSX/JS expression lowerer for `aether_compose_compiler`.

pub mod comprehensions;
pub mod const_fold;
pub mod i18n;
pub mod methods;

use crate::ast::{BinOp, Expr, Stmt, StringPart, UnaryOp, WhenBranch, WhenCond};
use crate::expr::comprehensions::{lower_lambda_expr_body, try_lower_comprehension};
use crate::expr::i18n::{try_lower_i18n_receiver_call, try_lower_i18n_top_call};
use crate::expr::methods::{try_lower_receiver_method, try_lower_top_call};
use crate::lower::styles::{try_lower_color_expr, try_lower_theme_expr};
use std::collections::{BTreeMap, BTreeSet};

/// Compile-time metadata for a `rememberInfiniteTransition().animateFloat(...)` /
/// `animateColor(...)` binding, lowered to SMIL `<animate>` / `<animateTransform>` inside
/// declarative `<svg>` or `frame.t` math inside immediate-mode `<canvas>`.
#[derive(Clone, Debug)]
pub struct InfiniteAnimSpec {
    pub initial_value: String,
    pub target_value: String,
    pub duration_ms: u64,
    pub delay_ms: u64,
    pub reverse: bool,
    pub is_color: bool,
}

/// The transition timing of an `animate*AsState` value or an enter / exit transition
/// (STATE_SEMANTICS.md §17, §30): a duration, delay and CSS easing, or a spring.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimatedValueSpec {
    pub duration_ms: i64,
    pub delay_ms: i64,
    /// A CSS timing function (`ease`, `cubic-bezier(...)`) or spring (`spring(bouncy)`).
    pub timing: String,
    pub is_spring: bool,
}

impl AnimatedValueSpec {
    /// A spring timing (`spring`, `spring(snappy)`, `spring(380, 0.8)`).
    pub fn spring(timing: &str) -> Self {
        Self { duration_ms: 0, delay_ms: 0, timing: timing.to_string(), is_spring: true }
    }

    /// A duration, delay and easing curve.
    pub fn curve(duration_ms: i64, delay_ms: i64, easing: &str) -> Self {
        Self { duration_ms, delay_ms, timing: easing.to_string(), is_spring: false }
    }

    /// The CSS `transition` entries for `property` (`width,height` names two).
    pub fn css_entry(&self, property: &str) -> String {
        property
            .split(',')
            .map(|p| {
                if self.is_spring && self.delay_ms == 0 {
                    format!("{p} {}", self.timing)
                } else if self.is_spring {
                    format!("{p} 0ms {} {}ms", self.timing, self.delay_ms)
                } else if self.delay_ms == 0 {
                    format!("{p} {}ms {}", self.duration_ms, self.timing)
                } else {
                    format!("{p} {}ms {} {}ms", self.duration_ms, self.timing, self.delay_ms)
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Compile-time metadata extracted from `remember { ExoPlayer.Builder(context).build()... }`
/// (plus any `DisposableEffect` / `LaunchedEffect` listener or media-item configuration).
#[derive(Clone, Debug, Default)]
pub struct ExoPlayerSpec {
    pub src: Option<Expr>,
    pub media_session_fields: Vec<(String, Expr)>,
    pub auto_play: Option<Expr>,
    pub loop_playback: Option<Expr>,
    pub muted: Option<Expr>,
    pub playback_rate: Option<Expr>,
    pub listeners: Vec<Expr>,
    pub target_node_id: String,
    pub used_imperatively: bool,
}

/// Lexical context for lowering Kotlin expressions into canonical TSX expressions.
#[derive(Clone, Debug, Default)]
pub struct ExprLowerContext {
    /// True inside an animated `Canvas` draw block, which runs in the canvas runtime (no
    /// `formatNumber`; numbers format with `frame.format`).
    pub draw_scope: bool,
    /// Maps Kotlin variable name -> canonical TSX expression or state identifier
    /// (e.g., `local_a11y_log` -> `a11yLog`, `sys` -> `__aether_sys__`).
    pub aliases: BTreeMap<String, String>,
    /// Local loop/lambda parameter names that shadow outer aliases.
    pub local_vars: BTreeSet<String>,
    /// Maps local `Regex` variable name -> regex pattern string.
    pub regex_vars: BTreeMap<String, String>,
    /// Data class names declared in the current file or workspace (`TodoItem(...)` -> `{ ... }`).
    pub data_classes: BTreeMap<String, Vec<(String, Option<String>)>>,
    /// Maps `rememberQuery` variable name -> query id (`feedQuery` -> `feed`).
    pub query_vars: BTreeMap<String, String>,
    /// Maps `rememberEntitySet` variable name -> entity set id (`catalogSet` -> `catalog`).
    pub entity_set_vars: BTreeMap<String, String>,
    /// Maps `camelCase` modifier method name -> `kebab-case` CSS class from `global.css`.
    pub css_modifier_classes: BTreeMap<String, String>,
    /// Maps `fun Modifier.<name>` extension function name -> `FunDecl`.
    pub modifier_extensions: BTreeMap<String, crate::ast::FunDecl>,
    /// Maps parameter or local `val` name -> bound AST `Expr` for structural resolution.
    pub expr_aliases: BTreeMap<String, Expr>,
    /// Same-file `@Composable` helper functions available for call-site inlining.
    pub composable_helpers: BTreeMap<String, crate::ast::FunDecl>,
    /// All `@Composable` overloads by function name for arity-aware inlining.
    pub composable_overloads: BTreeMap<String, Vec<crate::ast::FunDecl>>,
    /// Pure/action non-`@Composable` helper functions available for call-site inlining.
    pub helper_funs: BTreeMap<String, crate::ast::FunDecl>,
    /// Bound `@Composable () -> Unit` slot arguments when inlining a helper.
    pub slot_lambdas: BTreeMap<String, (crate::ast::LambdaExpr, Box<ExprLowerContext>)>,
    /// Parameter names of workspace component modules (`TutorialHeader` -> `["prevPath", ...]`).
    pub component_param_names: BTreeMap<String, Vec<String>>,
    /// State or local variable names known to hold list/array values.
    pub list_vars: BTreeSet<String>,
    /// State, parameter, or local variable names known to hold integer (`Int` / `Long`) values.
    pub int_vars: BTreeSet<String>,
    /// Top-level derived `val` names in the entry function that already have `const <name> = ...`.
    pub top_level_derived_vars: BTreeSet<String>,
    /// Maps top-level derived `val` name -> lowered JS initializer expression string.
    pub derived_js_inits: BTreeMap<String, String>,
    /// Data class computed `val` getters (`prop_name -> (field_names, init_expr)`).
    pub data_class_getters: BTreeMap<String, (Vec<String>, Expr)>,
    /// Data class member methods (`method_name -> (field_names, FunDecl)`).
    pub data_class_methods: BTreeMap<String, (Vec<String>, crate::ast::FunDecl)>,
    /// Active helper inlining stack to guard against recursive calls.
    pub inline_stack: Vec<String>,
    /// Tight fixed container height in `dp` propagated to direct single-line `Text` children.
    pub tight_container_height: Option<f64>,
    /// Available vertical height budget `(inner_h_dp, parent_has_single_child)` propagated from a
    /// fixed-height `Box`/`Card` to its direct `Column` child.
    pub parent_content_height_budget: Option<(f64, bool)>,
    /// Tight line-height scale factor (`0.75..1.25`) propagated to direct `Text` children of a
    /// fixed-height `Column` with ink-measured padding and spacing.
    pub tight_line_height_scale: Option<f64>,
    /// True when lowering direct children of a flex-wrapping container (`FlowRow`/`FlowColumn` or
    /// `.flexWrap("wrap")`), where `flexBasis: 0` would suppress line wrapping.
    pub in_flex_wrap: bool,
    /// App `icons` configuration (`material` & `custom`).
    pub icons_config: aether_common::icons_config::IconsConfig,
    /// `rememberInfiniteTransition().animateFloat(...)` / `animateColor(...)` bindings.
    pub infinite_anims: BTreeMap<String, InfiniteAnimSpec>,
    /// `animate*AsState(...)` values and their transition timing.
    pub animated_values: BTreeMap<String, AnimatedValueSpec>,
    /// Media3 `ExoPlayer` instances declared via `remember { ExoPlayer.Builder(...)... }`.
    pub exo_players: BTreeMap<String, ExoPlayerSpec>,
    /// Active `LocalLayoutDirection` (`"rtl"`, `"ltr"`, `"end"`, `"auto"`) from
    /// `CompositionLocalProvider`.
    pub layout_direction: Option<String>,
    /// True when an enclosing `CompositionLocalProvider` flipped `LocalLayoutDirection` solely to
    /// anchor a `ModalNavigationDrawer` on the right/end edge (so inner `Ltr` resets don't emit
    /// redundant `dir="ltr"` attributes).
    pub drawer_rtl_active: bool,
    /// Known inner pixel width of the enclosing fixed-size container, used for `Canvas` `viewBox`.
    pub container_width: Option<f64>,
    /// Known inner pixel height of the enclosing fixed-size container, used for `Canvas`
    /// `viewBox`.
    pub container_height: Option<f64>,
}

impl ExprLowerContext {
    pub fn new() -> Self {
        Self::default()
    }

    /// Unwrap an identifier through `expr_aliases` (if not shadowed by a non-derived `local_vars`
    /// binding).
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
                Expr::This(_) => {
                    if let Some(target) = self.expr_aliases.get("this") {
                        expr = target;
                        continue;
                    }
                }
                Expr::Member { target, name, .. } => {
                    if let Expr::Ident(t_ident, _) = target.as_ref() {
                        if let Some(aliased) = self.expr_aliases.get(&format!("{t_ident}.{name}")) {
                            expr = aliased;
                            continue;
                        }
                    }
                    if let Expr::Member { target: inner_t, name: inner_n, .. } = target.as_ref() {
                        if let Expr::Ident(t_ident, _) = inner_t.as_ref() {
                            if let Some(aliased) =
                                self.expr_aliases.get(&format!("{t_ident}.{inner_n}.{name}"))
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

    /// True if `expr` is statically known to evaluate to a list/array.
    pub fn is_list_expr(&self, expr: &Expr) -> bool {
        let resolved = self.resolve_expr(expr);
        match resolved {
            Expr::Ident(name, _) => self.list_vars.contains(name),
            Expr::Member { target, name, .. } => {
                if name == "indices" {
                    return true;
                }
                if name == "entries" {
                    if let Expr::Ident(t_ident, _) = target.as_ref() {
                        if self.aliases.contains_key(&format!("{t_ident}.entries")) {
                            return true;
                        }
                    }
                }
                false
            }
            Expr::Call { callee, .. } => match callee.as_ref() {
                Expr::Ident(n, _) => matches!(
                    n.as_str(),
                    "listOf"
                        | "mutableListOf"
                        | "mutableStateListOf"
                        | "arrayListOf"
                        | "arrayOf"
                        | "emptyList"
                        | "listOfNotNull"
                        | "setOf"
                        | "mutableSetOf"
                        | "hashSetOf"
                        | "linkedSetOf"
                        | "emptySet"
                        | "Pair"
                        | "Triple"
                        | "List"
                        | "MutableList"
                        | "ArrayDeque"
                        | "HashSet"
                        | "LinkedHashSet"
                        | "Array"
                        | "IntArray"
                        | "LongArray"
                        | "BooleanArray"
                        | "DoubleArray"
                        | "FloatArray"
                ),
                Expr::Member { target, name, .. } => match name.as_str() {
                    "slice" | "take" | "drop" | "dropLast" | "takeLast" | "reversed" | "plus"
                    | "minus" => self.is_list_expr(target),
                    "filter" | "filterNot" | "filterIndexed" | "filterNotNull" | "map"
                    | "mapIndexed" | "mapNotNull" | "flatMap" | "sorted" | "sortedDescending"
                    | "sortedBy" | "sortedByDescending" | "distinct" | "distinctBy" | "toList"
                    | "toMutableList" | "toSet" | "toMutableSet" | "split" | "lines" | "downTo"
                    | "step" | "shuffled" => true,
                    "values" => {
                        matches!(target.as_ref(), Expr::Ident(t, _) if self.aliases.contains_key(&format!("{t}.entries")))
                    }
                    _ => false,
                },
                _ => false,
            },
            Expr::Binary { op: BinOp::Range | BinOp::RangeUntil, .. } => true,
            Expr::Binary { op: BinOp::Add | BinOp::Sub, left, .. } => self.is_list_expr(left),
            Expr::IfExpr { then_branch, else_branch, .. } => {
                let branch_is_list = |stmts: &[Stmt]| match stmts.last() {
                    Some(Stmt::Expr(e)) | Some(Stmt::Return { value: Some(e), .. }) => {
                        self.is_list_expr(e)
                    }
                    _ => false,
                };
                branch_is_list(then_branch) || branch_is_list(else_branch)
            }
            _ => false,
        }
    }

    /// True if `expr` is statically known to evaluate to a string.
    pub fn is_definitely_string(&self, expr: &Expr) -> bool {
        let resolved = self.resolve_expr(expr);
        match resolved {
            Expr::StringLit(_, _) | Expr::StringTemplate(_, _) => true,
            Expr::Binary { op: BinOp::Add, left, right, .. } => {
                self.is_definitely_string(left) || self.is_definitely_string(right)
            }
            Expr::Binary { op: BinOp::Elvis, right, .. } => self.is_definitely_string(right),
            Expr::Call { callee, .. } => match callee.as_ref() {
                Expr::Ident(n, _) => {
                    matches!(n.as_str(), "stringResource" | "pluralStringResource")
                }
                Expr::Member { name, .. } => matches!(
                    name.as_str(),
                    "toString"
                        | "trim"
                        | "trimStart"
                        | "trimEnd"
                        | "lowercase"
                        | "uppercase"
                        | "substring"
                        | "substringBefore"
                        | "substringAfter"
                        | "substringBeforeLast"
                        | "substringAfterLast"
                        | "replace"
                        | "replaceFirst"
                        | "replaceFirstChar"
                        | "capitalize"
                        | "decapitalize"
                        | "removePrefix"
                        | "removeSuffix"
                        | "removeSurrounding"
                        | "padStart"
                        | "padEnd"
                        | "joinToString"
                        | "format"
                        | "orEmpty"
                        | "ifEmpty"
                        | "ifBlank"
                ),
                _ => false,
            },
            Expr::IfExpr { then_branch, else_branch, .. } => {
                let branch_is_str = |stmts: &[Stmt]| match stmts.last() {
                    Some(Stmt::Expr(e)) | Some(Stmt::Return { value: Some(e), .. }) => {
                        self.is_definitely_string(e)
                    }
                    _ => false,
                };
                branch_is_str(then_branch) || branch_is_str(else_branch)
            }
            _ => false,
        }
    }

    /// Infers `data class` field definitions when `expr` (or its `when`/`if`
    /// branches) constructs a known `data class`.
    fn infer_data_class_fields(&self, expr: &Expr) -> Option<Vec<(String, Option<String>)>> {
        let resolved = self.resolve_expr(expr);
        match resolved {
            Expr::Call { callee, .. } => {
                if let Expr::Ident(cls_name, _) = callee.as_ref() {
                    self.data_classes.get(cls_name).cloned()
                } else {
                    None
                }
            }
            Expr::WhenExpr { branches, .. } => {
                branches.iter().find_map(|b| match b.body.last()? {
                    Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => {
                        self.infer_data_class_fields(e)
                    }
                    _ => None,
                })
            }
            Expr::IfExpr { then_branch, else_branch, .. } => {
                let from_stmts = |stmts: &[Stmt]| -> Option<Vec<(String, Option<String>)>> {
                    match stmts.last()? {
                        Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => {
                            self.infer_data_class_fields(e)
                        }
                        _ => None,
                    }
                };
                from_stmts(then_branch).or_else(|| from_stmts(else_branch))
            }
            _ => None,
        }
    }

    /// Binds destructured variable names (`val (a, b) = expr`) in `self.aliases`,
    /// resolving `data class` constructor calls to `.field` accesses and tuples/lists to `[i]`.
    pub fn bind_destructured_prop(&mut self, names: &[String], init: &Expr, rhs_js: &str) {
        let data_fields = self.infer_data_class_fields(init);
        for (idx, dname) in names.iter().enumerate() {
            if dname == "_" || dname.is_empty() {
                continue;
            }
            self.local_vars.remove(dname);
            self.top_level_derived_vars.remove(dname);
            self.expr_aliases.remove(dname);
            let elem_js = if let Some(fields) = &data_fields {
                if let Some((f_name, _)) = fields.get(idx) {
                    format!("({rhs_js}).{f_name}")
                } else {
                    format!("({rhs_js})[{idx}]")
                }
            } else {
                format!("({rhs_js})[{idx}]")
            };
            self.aliases.insert(dname.clone(), elem_js);
        }
    }

    fn is_nan_producing_call(expr: &Expr) -> bool {
        if let Expr::Call { callee, .. } = expr {
            if let Expr::Member { name, .. } = callee.as_ref() {
                return matches!(
                    name.as_str(),
                    "toIntOrNull"
                        | "toLongOrNull"
                        | "toDoubleOrNull"
                        | "toFloatOrNull"
                        | "digitToIntOrNull"
                );
            }
        }
        false
    }

    /// Lowers a Kotlin `item in right` or `item !in right` membership check,
    /// handling both collection membership (`.includes(...)`) and numeric/char
    /// range bounds (`item >= lo && item <= hi`).
    pub fn lower_in_condition(&self, item_js: &str, right: &Expr, negated: bool) -> String {
        let resolved_right = self.resolve_expr(right);
        if let Expr::Binary {
            op: op @ (BinOp::Range | BinOp::RangeUntil),
            left: r_lo,
            right: r_hi,
            ..
        } = resolved_right
        {
            let lo = self.lower_expr(r_lo);
            let hi = self.lower_expr(r_hi);
            let cmp_hi = if *op == BinOp::Range { "<=" } else { "<" };
            let cond = format!("({item_js} >= {lo} && {item_js} {cmp_hi} {hi})");
            return if negated { format!("!{cond}") } else { cond };
        }
        if let Expr::Call { callee, args, .. } = resolved_right {
            if args.len() == 1 {
                if let Expr::Member { target, name, .. } = callee.as_ref() {
                    match name.as_str() {
                        "downTo" => {
                            let hi = self.lower_expr(target);
                            let lo = self.lower_expr(&args[0].value);
                            let cond = format!("({item_js} >= {lo} && {item_js} <= {hi})");
                            return if negated { format!("!{cond}") } else { cond };
                        }
                        "rangeTo" | "rangeUntil" | "until" => {
                            let lo = self.lower_expr(target);
                            let hi = self.lower_expr(&args[0].value);
                            let cmp_hi = if name == "rangeTo" { "<=" } else { "<" };
                            let cond = format!("({item_js} >= {lo} && {item_js} {cmp_hi} {hi})");
                            return if negated { format!("!{cond}") } else { cond };
                        }
                        _ => {}
                    }
                }
            }
        }
        let coll = self.lower_expr(right);
        if negated {
            format!("!{coll}.includes({item_js})")
        } else {
            format!("{coll}.includes({item_js})")
        }
    }

    /// The JS for an `AetherSys` field (`sys.locale`, `sys.platform`, ...).
    fn lower_sys_member(name: &str) -> Option<String> {
        Some(match name {
            "locale" => "i18n.language".to_string(),
            "deviceLocale" => "navigator.language".to_string(),
            "dir" => "i18n.dir()".to_string(),
            // `"web"`, `"android"` or `"ios"`, as React Native's `Platform.OS`.
            "platform" => "Platform.OS".to_string(),
            other => format!("Aether.sys.{other}"),
        })
    }

    /// True if `expr` is statically known to evaluate to a 32/64-bit integer (`Int` or `Long`).
    pub fn is_int_expr(&self, expr: &Expr) -> bool {
        let resolved = self.resolve_expr(expr);
        match resolved {
            Expr::IntLit(_, _) => true,
            Expr::Ident(name, _) => self.int_vars.contains(name),
            Expr::Unary { op: UnaryOp::Neg | UnaryOp::Pos, expr: inner, .. } => {
                self.is_int_expr(inner)
            }
            Expr::Binary {
                op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem,
                left,
                right,
                ..
            } => self.is_int_expr(left) && self.is_int_expr(right),
            Expr::Member { name, .. } => {
                if matches!(name.as_str(), "size" | "length" | "lastIndex" | "code") {
                    return true;
                }
                if let Some((_, getter_expr)) = self.data_class_getters.get(name) {
                    return self.is_int_expr(getter_expr);
                }
                false
            }
            Expr::WhenExpr { branches, .. } => {
                !branches.is_empty()
                    && branches.iter().all(|b| match b.body.last() {
                        Some(Stmt::Expr(e)) | Some(Stmt::Return { value: Some(e), .. }) => {
                            self.is_int_expr(e)
                        }
                        _ => false,
                    })
            }
            Expr::Call { callee, args, .. } => match callee.as_ref() {
                Expr::Ident(n, _) => match n.as_str() {
                    "mutableIntStateOf" | "mutableLongStateOf" => true,
                    "abs" | "min" | "max" => {
                        !args.is_empty() && args.iter().all(|a| self.is_int_expr(&a.value))
                    }
                    _ => false,
                },
                Expr::Member { target, name, .. } => match name.as_str() {
                    "toInt" | "toLong" | "toIntOrNull" | "toLongOrNull" | "roundToInt"
                    | "roundToLong" | "digitToInt" | "digitToIntOrNull" | "indexOf"
                    | "lastIndexOf" | "indexOfFirst" | "indexOfLast" | "count" | "floorDiv"
                    | "mod" | "shl" | "shr" | "ushr" | "xor" | "and" | "or" | "inv"
                    | "compareTo" => true,
                    "coerceIn" | "coerceAtLeast" | "coerceAtMost" => {
                        self.is_int_expr(target) && args.iter().all(|a| self.is_int_expr(&a.value))
                    }
                    _ => false,
                },
                _ => false,
            },
            Expr::IfExpr { then_branch, else_branch, .. } => {
                let branch_is_int = |stmts: &[Stmt]| match stmts.last() {
                    Some(Stmt::Expr(e)) | Some(Stmt::Return { value: Some(e), .. }) => {
                        self.is_int_expr(e)
                    }
                    _ => false,
                };
                !then_branch.is_empty()
                    && !else_branch.is_empty()
                    && branch_is_int(then_branch)
                    && branch_is_int(else_branch)
            }
            _ => false,
        }
    }

    fn collect_list_concat_parts<'a>(&'a self, expr: &'a Expr, out: &mut Vec<&'a Expr>) {
        if let Expr::Binary { op: BinOp::Add, left, right, .. } = expr {
            if self.is_list_expr(left) {
                self.collect_list_concat_parts(left, out);
                self.collect_list_concat_parts(right, out);
                return;
            }
        }
        out.push(expr);
    }

    /// Lower a Kotlin `Expr` into a JavaScript/TSX expression string.
    pub fn lower_expr(&self, expr: &Expr) -> String {
        let resolved_for_style = self.resolve_expr(expr);
        if let Some(theme_val) = try_lower_theme_expr(resolved_for_style) {
            return quote_js_string(&theme_val);
        }
        if let Some(color_val) = try_lower_color_expr(resolved_for_style) {
            return quote_js_string(&color_val);
        }

        match expr {
            Expr::IntLit(v, _) => v.to_string(),
            Expr::FloatLit(v, _) => format_float(*v),
            Expr::BoolLit(v, _) => v.to_string(),
            Expr::NullLit(_) => "null".to_string(),
            Expr::StringLit(s, _) => quote_js_string(s),
            Expr::StringTemplate(parts, _) => self.lower_string_template(parts),
            Expr::Ident(name, _) => {
                if !self.local_vars.contains(name) {
                    if let Some(mapped) = self.aliases.get(name) {
                        return mapped.clone();
                    }
                }
                name.clone()
            }
            Expr::This(_) => {
                self.aliases.get("this").cloned().unwrap_or_else(|| "this".to_string())
            }
            Expr::Unary { op, expr: inner, .. } => {
                let inner_s = self.lower_expr(inner);
                match op {
                    UnaryOp::Neg => format!("-{inner_s}"),
                    UnaryOp::Pos => format!("+{inner_s}"),
                    UnaryOp::Not => format!("!({inner_s})"),
                    UnaryOp::PreInc => format!("++{inner_s}"),
                    UnaryOp::PreDec => format!("--{inner_s}"),
                    UnaryOp::PostInc => format!("{inner_s}++"),
                    UnaryOp::PostDec => format!("{inner_s}--"),
                    UnaryOp::NotNullAssert => inner_s,
                }
            }
            Expr::Binary { op, left, right, .. } => {
                if *op == BinOp::In {
                    let item = self.lower_expr(left);
                    return self.lower_in_condition(&item, right, false);
                }
                if *op == BinOp::NotIn {
                    let item = self.lower_expr(left);
                    return self.lower_in_condition(&item, right, true);
                }
                if *op == BinOp::Range || *op == BinOp::RangeUntil {
                    if let Some(nums) = crate::expr::const_fold::eval_static_int_range(expr) {
                        let elems: Vec<String> = nums.into_iter().map(|n| n.to_string()).collect();
                        return format!("[{}]", elems.join(", "));
                    }
                    let lo = self.lower_expr(left);
                    let hi = self.lower_expr(right);
                    let len_expr = if *op == BinOp::Range {
                        format!("Math.max(0, ({hi}) - ({lo}) + 1)")
                    } else {
                        format!("Math.max(0, ({hi}) - ({lo}))")
                    };
                    return format!("Array.from({{length: {len_expr}}}, (_, __i) => ({lo}) + __i)");
                }
                if *op == BinOp::Sub && self.is_list_expr(left) {
                    let l = self.lower_expr(left);
                    let r = self.lower_expr(right);
                    if self.is_list_expr(right) {
                        return format!("{l}.filter((__x) => !{r}.includes(__x))");
                    }
                    return format!("{l}.filter((__x) => __x !== {r})");
                }
                if *op == BinOp::Add {
                    if self.is_list_expr(left) {
                        let mut parts = Vec::new();
                        self.collect_list_concat_parts(expr, &mut parts);
                        let mut items = Vec::new();
                        for part in parts {
                            let resolved_part = self.resolve_expr(part);
                            if let Expr::Call { callee, args, .. } = resolved_part {
                                if matches!(
                                    callee.as_ref(),
                                    Expr::Ident(n, _)
                                        if matches!(
                                            n.as_str(),
                                            "listOf"
                                                | "mutableListOf"
                                                | "arrayListOf"
                                                | "arrayOf"
                                                | "setOf"
                                                | "mutableSetOf"
                                        )
                                ) {
                                    for a in args {
                                        items.push(self.lower_expr(&a.value));
                                    }
                                    continue;
                                }
                                if matches!(
                                    callee.as_ref(),
                                    Expr::Ident(n, _) if n == "emptyList" || n == "emptySet"
                                ) {
                                    continue;
                                }
                            }
                            if self.is_list_expr(part) {
                                items.push(format!("...{}", self.lower_expr(part)));
                            } else {
                                items.push(self.lower_expr(part));
                            }
                        }
                        return format!("[{}]", items.join(", "));
                    }
                    if let Expr::Call { callee, args, .. } = right.as_ref() {
                        if matches!(
                            callee.as_ref(),
                            Expr::Ident(n, _)
                                if matches!(
                                    n.as_str(),
                                    "listOf"
                                        | "mutableListOf"
                                        | "arrayListOf"
                                        | "arrayOf"
                                        | "setOf"
                                        | "mutableSetOf"
                                )
                        ) {
                            let l = self.lower_expr(left);
                            let mut items = vec![format!("...{l}")];
                            for a in args {
                                items.push(self.lower_expr(&a.value));
                            }
                            return format!("[{}]", items.join(", "));
                        }
                    }
                }
                let l = self.lower_expr(left);
                let r = self.lower_expr(right);
                if *op == BinOp::Add {
                    if let Expr::StringLit(s, _) = self.resolve_expr(left) {
                        if s.len() == 1
                            && s.as_bytes()[0].is_ascii_alphabetic()
                            && self.is_int_expr(right)
                        {
                            let start_b = s.as_bytes()[0];
                            let end_b = if start_b.is_ascii_uppercase() { b'Z' } else { b'z' };
                            let chars: Vec<String> =
                                (start_b..=end_b).map(|b| format!("\"{}\"", b as char)).collect();
                            return format!("([{}][({r})])", chars.join(", "));
                        }
                    }
                }
                if matches!(op, BinOp::Range | BinOp::RangeUntil) {
                    if let (Expr::StringLit(lo, _), Expr::StringLit(hi, _)) =
                        (self.resolve_expr(left), self.resolve_expr(right))
                    {
                        if lo.len() == 1 && hi.len() == 1 {
                            let lo_b = lo.as_bytes()[0];
                            let hi_b = hi.as_bytes()[0];
                            let end_b = if *op == BinOp::RangeUntil {
                                hi_b.saturating_sub(1)
                            } else {
                                hi_b
                            };
                            if lo_b <= end_b && end_b.saturating_sub(lo_b) <= 64 {
                                let chars: Vec<String> =
                                    (lo_b..=end_b).map(|b| format!("\"{}\"", b as char)).collect();
                                return format!("[{}]", chars.join(", "));
                            }
                        }
                    }
                }
                if *op == BinOp::To {
                    return format!("[{l}, {r}]");
                }
                if *op == BinOp::Div && self.is_int_expr(left) && self.is_int_expr(right) {
                    return format!("Math.trunc({l} / {r})");
                }
                if *op == BinOp::Elvis {
                    // `?:` falls back on null only, as `??` does: an empty string, `0` or
                    // `false` on the left is kept (write `x.ifEmpty { y }` to replace `""`).
                    // The `...OrNull()` parsers lower to calls that yield `NaN`, not null.
                    // `x ?: ""` / `x ?: 0` keep `||`: for a `String?` / `Int?` it is the same.
                    if Self::is_nan_producing_call(self.resolve_expr(left))
                        || matches!(self.resolve_expr(right), Expr::StringLit(s, _) if s.is_empty())
                        || (matches!(self.resolve_expr(right), Expr::IntLit(0, _))
                            && self.is_int_expr(left))
                    {
                        return format!("({l} || {r})");
                    }
                    return format!("({l} ?? {r})");
                }
                let op_str = match op {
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
                    BinOp::Elvis => "??",
                    BinOp::To => ":",
                    BinOp::Range | BinOp::RangeUntil | BinOp::In | BinOp::NotIn => "+",
                };
                format!("({l} {op_str} {r})")
            }
            Expr::IsCheck { expr: inner, negated, .. } => {
                let inner_s = self.lower_expr(inner);
                if *negated {
                    format!("({inner_s} == null)")
                } else {
                    format!("({inner_s} != null)")
                }
            }
            Expr::TypeCast { expr: inner, .. } => self.lower_expr(inner),
            Expr::Member { target, null_safe, name, .. } => {
                // Unit suffixes: `16.dp`, `14.sp`, `16.px` -> numeric literal
                if matches!(name.as_str(), "dp" | "sp" | "px") {
                    return self.lower_expr(target);
                }
                // `Dp.value` / `TextUnit.value` is the number itself, which is what a unit
                // literal lowers to (`elevation.value` where `elevation = 2.dp`). Only for
                // targets that resolve to a unit literal or number, never `MutableState.value`.
                let resolved = self.resolve_expr(target);
                let is_unit_or_number = matches!(
                    resolved,
                    Expr::Member { name: unit, .. } if matches!(unit.as_str(), "dp" | "sp" | "px")
                ) || matches!(
                    resolved,
                    Expr::IntLit(..) | Expr::FloatLit(..)
                );
                if name == "value" && is_unit_or_number {
                    return self.lower_expr(target);
                }
                if matches!(name.as_str(), "pct" | "percent") {
                    let v = self.lower_expr(target);
                    return quote_js_string(&format!("{v}%"));
                }
                if matches!(name.as_str(), "vh" | "vw" | "em" | "rem") {
                    let v = self.lower_expr(target);
                    return quote_js_string(&format!("{v}{name}"));
                }
                if let Some(col) = crate::lower::styles::try_lower_color_expr(expr) {
                    return quote_js_string(&col);
                }
                // `LocalAetherSys.current.platform` read inline, as `sys.platform` after
                // `val sys = LocalAetherSys.current`.
                if let Expr::Member { target: local, name: current, .. } = target.as_ref() {
                    if current == "current"
                        && matches!(local.as_ref(), Expr::Ident(n, _) if n == "LocalAetherSys")
                    {
                        if let Some(js) = Self::lower_sys_member(name) {
                            return js;
                        }
                    }
                }
                // `sys.locale`, `sys.deviceLocale`, `sys.dir`, `state.<key>`, or `ObjectName.CONST`
                if let Expr::Ident(t_ident, _) = target.as_ref() {
                    if t_ident == "ComponentVariant" || t_ident == "LayoutDirection" {
                        return quote_js_string(&name.to_ascii_lowercase());
                    }
                    if t_ident == "TextDecoration" {
                        let d = match name.as_str() {
                            "Underline" | "underline" => "underline",
                            "LineThrough" | "lineThrough" => "line-through",
                            _ => "none",
                        };
                        return quote_js_string(d);
                    }
                    if t_ident == "LocalLayoutDirection" && name == "current" {
                        return "Aether.sys.dir".to_string();
                    }
                    if t_ident == "Locale" && name == "current" {
                        return "navigator.language".to_string();
                    }
                    if t_ident == "ComponentSize" {
                        let mapped = match name.to_ascii_lowercase().as_str() {
                            "extrasmall" | "xs" => "xs",
                            "small" | "sm" => "sm",
                            "medium" | "md" => "md",
                            "large" | "lg" => "lg",
                            "extralarge" | "xl" => "xl",
                            other => return quote_js_string(other),
                        };
                        return quote_js_string(mapped);
                    }
                    if let Some(mapped) = self.aliases.get(&format!("{t_ident}.{name}")) {
                        return mapped.clone();
                    }
                    if t_ident == "state" && !self.local_vars.contains("state") {
                        if let Some(mapped) = self.aliases.get(name) {
                            return mapped.clone();
                        }
                        return name.clone();
                    }
                    if self.aliases.get(t_ident).map(String::as_str) == Some("__aether_sys__")
                        || t_ident == "sys"
                    {
                        if let Some(js) = Self::lower_sys_member(name) {
                            return js;
                        }
                    }
                    if let Some(q_id) = self.query_vars.get(t_ident) {
                        match name.as_str() {
                            "data" => return q_id.clone(),
                            "loading" | "isLoading" => return format!("{q_id}_loading"),
                            "error" => return format!("{q_id}_error"),
                            _ => {}
                        }
                    }
                    if let Some(es_id) = self.entity_set_vars.get(t_ident) {
                        match name.as_str() {
                            "items" => return es_id.clone(),
                            "loading" | "isLoading" => return format!("{es_id}_meta.loading"),
                            "error" => return format!("{es_id}_meta.error"),
                            "hasMore" => return format!("{es_id}_meta.hasMore"),
                            _ => {}
                        }
                    }
                }
                if let Expr::Ident(t_ident, _) = target.as_ref() {
                    if t_ident == "DrawerValue" {
                        match name.as_str() {
                            "Open" => return "true".to_string(),
                            "Closed" => return "false".to_string(),
                            _ => {}
                        }
                    }
                    if let Some(mapped) = self.aliases.get(&format!("{t_ident}.{name}")) {
                        return mapped.clone();
                    }
                }
                if let Expr::Member { target: inner_t, name: inner_n, .. } = target.as_ref() {
                    if let Expr::Ident(t_ident, _) = inner_t.as_ref() {
                        if t_ident == "LocalConfiguration" && inner_n == "current" {
                            if name == "screenWidthDp" {
                                return "__ae_viewportWidth".to_string();
                            }
                            if name == "screenHeightDp" {
                                return "__ae_viewportHeight".to_string();
                            }
                        }
                        if t_ident == "kotlin" && inner_n == "math" {
                            match name.as_str() {
                                "PI" => return "Math.PI".to_string(),
                                "E" => return "Math.E".to_string(),
                                _ => {}
                            }
                        }
                        if let Some(mapped) =
                            self.aliases.get(&format!("{t_ident}.{inner_n}.{name}"))
                        {
                            return mapped.clone();
                        }
                    }
                }
                let recv = self.lower_expr(target);
                let dot = if *null_safe { "?." } else { "." };
                if matches!(name.as_str(), "size" | "length") {
                    return format!("{recv}{dot}length");
                }
                if name == "lastIndex" {
                    return format!("({recv}{dot}length - 1)");
                }
                if name == "indices" {
                    return format!("Array.from({{length: {recv}{dot}length}}, (_, __i) => __i)");
                }
                if !*null_safe {
                    let getter_guard = format!("__getter_{name}");
                    if !self.inline_stack.contains(&getter_guard) {
                        if let Some((field_names, getter_expr)) = self.data_class_getters.get(name)
                        {
                            let mut sub_ctx = self.clone();
                            sub_ctx.inline_stack.push(getter_guard);
                            sub_ctx.aliases.insert("this".to_string(), recv.clone());
                            for f in field_names {
                                sub_ctx.local_vars.remove(f);
                                sub_ctx.aliases.insert(f.clone(), format!("{recv}.{f}"));
                            }
                            return format!("({})", sub_ctx.lower_expr(getter_expr));
                        }
                    }
                }
                let is_data_field = self
                    .data_classes
                    .values()
                    .any(|fields| fields.iter().any(|(fnm, _)| fnm == name));
                if !is_data_field {
                    if name == "first" {
                        return format!("{recv}[0]");
                    }
                    if name == "second" {
                        return format!("{recv}[1]");
                    }
                    if name == "third" {
                        return format!("{recv}[2]");
                    }
                    if name == "code" {
                        return format!("{recv}{dot}charCodeAt(0)");
                    }
                }
                if name == "keys" {
                    return format!("Object.keys({recv})");
                }
                if name == "values" {
                    return format!("Object.values({recv})");
                }
                if name == "entries" {
                    return format!("Object.entries({recv})");
                }
                if name == "dayOfMonth" {
                    return format!("{recv}{dot}getUTCDate()");
                }
                if name == "monthValue" {
                    return format!("({recv}{dot}getUTCMonth() + 1)");
                }
                format!("{recv}{dot}{name}")
            }
            Expr::Index { target, index, .. } => {
                let recv = self.lower_expr(target);
                // `row["title"]` on an Aether data map is the property `row.title`.
                if let Expr::StringLit(key, _) = index.as_ref() {
                    if is_valid_js_ident(key) && is_dotted_map_target(&recv) {
                        return format!("{recv}.{key}");
                    }
                }
                let idx = self.lower_expr(index);
                format!("{recv}[{idx}]")
            }
            Expr::Call { callee, args, trailing_lambda, .. } => {
                if let Some(nums) = crate::expr::const_fold::eval_static_int_range(expr) {
                    let elems: Vec<String> = nums.into_iter().map(|n| n.to_string()).collect();
                    return format!("[{}]", elems.join(", "));
                }
                // An aliased zero-argument method (`state.requireOffset()`) reads its alias.
                if let (Expr::Member { target, name, .. }, true, None) =
                    (callee.as_ref(), args.is_empty(), trailing_lambda)
                {
                    if let Expr::Ident(t_ident, _) = target.as_ref() {
                        if let Some(mapped) = self.aliases.get(&format!("{t_ident}.{name}()")) {
                            return mapped.clone();
                        }
                    }
                }
                // 1. Check comprehension methods (`.filter { ... }`, `.map { ... }`, etc.)
                if let Expr::Member { target, null_safe, name, .. } = callee.as_ref() {
                    if let Some(comp) = try_lower_comprehension(
                        target,
                        name,
                        args,
                        trailing_lambda.as_deref(),
                        self,
                    ) {
                        return comp;
                    }
                    if let Some(i18n_m) = try_lower_i18n_receiver_call(target, name, args, self) {
                        return i18n_m;
                    }
                    let is_kotlin_math = matches!(
                        target.as_ref(),
                        Expr::Member { target: t2, name: n2, .. }
                            if n2 == "math" && matches!(t2.as_ref(), Expr::Ident(k, _) if k == "kotlin")
                    ) || matches!(target.as_ref(), Expr::Ident(m, _) if m == "Math");
                    if is_kotlin_math {
                        if let Some(math_call) = try_lower_top_call(name, args, self) {
                            return math_call;
                        }
                    }
                    if let Some(m) = try_lower_receiver_method(
                        target,
                        *null_safe,
                        name,
                        args,
                        trailing_lambda.as_deref(),
                        self,
                    ) {
                        return m;
                    }
                    // Check data class member methods (`item.totalPrice(tax)`)
                    let method_guard = format!("__method_{name}");
                    if !self.inline_stack.contains(&method_guard) {
                        if let Some((field_names, method_decl)) = self.data_class_methods.get(name)
                        {
                            if can_inline_helper_as_expr(method_decl) {
                                let recv = self.lower_expr(target);
                                let mut sub_ctx = self.clone();
                                sub_ctx.inline_stack.push(method_guard);
                                sub_ctx.aliases.insert("this".to_string(), recv.clone());
                                for f in field_names {
                                    sub_ctx.local_vars.remove(f);
                                    sub_ctx.aliases.insert(f.clone(), format!("{recv}.{f}"));
                                }
                                if let Some(inlined) =
                                    sub_ctx.inline_helper_decl_call(method_decl, args)
                                {
                                    return inlined;
                                }
                            }
                        }
                    }
                    if name == "also" && args.is_empty() {
                        if let Some(tl) = trailing_lambda {
                            let param = tl
                                .params
                                .first()
                                .and_then(|p| match p {
                                    crate::ast::LambdaParam::Single(s) => Some(s.as_str()),
                                    _ => None,
                                })
                                .unwrap_or("it");
                            let recv = self.lower_expr(target);
                            let mut sub_ctx = self.clone();
                            sub_ctx.local_vars.insert(param.to_string());
                            sub_ctx.aliases.remove(param);
                            let body_js =
                                crate::lower::actions::lower_also_block(&tl.body, &sub_ctx);
                            return format!(
                                "(({param}) => {{ {body_js}; return {param}; }})({recv})"
                            );
                        }
                    }
                }
                // 2. Check top-level i18n or standard functions
                if let Expr::Ident(fn_name, _) = callee.as_ref() {
                    if matches!(
                        fn_name.as_str(),
                        "List"
                            | "MutableList"
                            | "Array"
                            | "IntArray"
                            | "LongArray"
                            | "BooleanArray"
                            | "DoubleArray"
                            | "FloatArray"
                    ) && args.len() == 1
                    {
                        if let Some(tl) = trailing_lambda {
                            let param = tl
                                .params
                                .first()
                                .and_then(|p| match p {
                                    crate::ast::LambdaParam::Single(s) => Some(s.as_str()),
                                    _ => None,
                                })
                                .unwrap_or("it");
                            if let Some(n) =
                                crate::expr::const_fold::eval_static_int(&args[0].value)
                            {
                                if (0..=256).contains(&n) {
                                    let mut elems = Vec::with_capacity(n as usize);
                                    for i in 0..n {
                                        let mut sub_ctx = self.clone();
                                        sub_ctx.local_vars.remove(param);
                                        sub_ctx.aliases.insert(param.to_string(), i.to_string());
                                        sub_ctx.expr_aliases.insert(
                                            param.to_string(),
                                            Expr::IntLit(i, crate::diag::Span::default()),
                                        );
                                        sub_ctx.int_vars.insert(param.to_string());
                                        elems.push(lower_lambda_expr_body(&tl.body, &sub_ctx));
                                    }
                                    return format!("[{}]", elems.join(", "));
                                }
                            }
                            let n_js = self.lower_expr(&args[0].value);
                            let mut sub_ctx = self.clone();
                            sub_ctx.local_vars.insert(param.to_string());
                            sub_ctx.int_vars.insert(param.to_string());
                            let body_js = lower_lambda_expr_body(&tl.body, &sub_ctx);
                            return format!(
                                "Array.from({{length: {n_js}}}, (_, {param}) => {body_js})"
                            );
                        }
                    }
                    if let Some(i18n_call) = try_lower_i18n_top_call(fn_name, args, self) {
                        return i18n_call;
                    }
                    if let Some(std_call) = try_lower_top_call(fn_name, args, self) {
                        return std_call;
                    }
                    // Inline pure helper functions (`fun formatTime(...) = ...`)
                    if let Some(helper) = self.helper_funs.get(fn_name) {
                        if can_inline_helper_as_expr(helper) {
                            if let Some(inlined) = self.inline_helper_decl_call(helper, args) {
                                return inlined;
                            }
                        } else if !args.is_empty()
                            && args.iter().all(|a| {
                                crate::expr::const_fold::eval_const_int_with_ctx(&a.value, self)
                                    .is_some()
                            })
                        {
                            if let Some(inlined) = self.inline_helper_decl_call(helper, args) {
                                let trimmed =
                                    inlined.trim_start_matches('(').trim_end_matches(')').trim();
                                if trimmed.parse::<i64>().is_ok()
                                    || trimmed == "true"
                                    || trimmed == "false"
                                {
                                    return trimmed.to_string();
                                }
                            }
                        }
                    }
                    // Data class constructor call `TodoItem(id = 1, text = "...")` -> `{ id: 1,
                    // text: '...' }`
                    if let Some(param_specs) = self.data_classes.get(fn_name) {
                        let mut field_strs = Vec::new();
                        let mut seen = BTreeSet::new();
                        for (idx, arg) in args.iter().enumerate() {
                            let field_name = arg
                                .name
                                .clone()
                                .or_else(|| param_specs.get(idx).map(|(n, _)| n.clone()))
                                .unwrap_or_else(|| format!("field_{idx}"));
                            seen.insert(field_name.clone());
                            let val_str = self.lower_expr(&arg.value);
                            field_strs.push(format!("{field_name}: {val_str}"));
                        }
                        for (p_name, p_def) in param_specs {
                            if !seen.contains(p_name) {
                                if let Some(def_val) = p_def {
                                    field_strs.push(format!("{p_name}: {def_val}"));
                                }
                            }
                        }
                        return format!("({{{}}})", field_strs.join(", "));
                    }
                }

                let callee_s = self.lower_expr(callee);
                let arg_strs: Vec<String> =
                    args.iter().map(|a| self.lower_expr(&a.value)).collect();
                format!("{callee_s}({})", arg_strs.join(", "))
            }
            Expr::Lambda(l) => lower_lambda_expr_body(&l.body, self),
            Expr::IfExpr { cond, then_branch, else_branch, .. } => {
                if let Some(b) = crate::expr::const_fold::eval_static_bool(cond, self) {
                    return if b {
                        lower_lambda_expr_body(then_branch, self)
                    } else if else_branch.is_empty() {
                        "null".to_string()
                    } else {
                        lower_lambda_expr_body(else_branch, self)
                    };
                }
                let c = self.lower_expr(cond);
                let t = lower_lambda_expr_body(then_branch, self);
                let f = if else_branch.is_empty() {
                    "null".to_string()
                } else {
                    lower_lambda_expr_body(else_branch, self)
                };
                format!("({c} ? {t} : {f})")
            }
            Expr::WhenExpr { subject, branches, .. } => {
                self.lower_when_expr(subject.as_deref(), branches)
            }
            Expr::TryExpr { try_body, .. } => lower_lambda_expr_body(try_body, self),
            Expr::ObjectLiteral { .. } => "{}".to_string(),
        }
    }

    fn lower_string_template(&self, parts: &[StringPart]) -> String {
        if parts.is_empty() {
            return "''".to_string();
        }
        if parts.len() == 1 {
            if let StringPart::Literal(s) = &parts[0] {
                return quote_js_string(s);
            }
        }
        let mut out = String::from("`");
        for part in parts {
            match part {
                StringPart::Literal(s) => {
                    for ch in s.chars() {
                        match ch {
                            '`' => out.push_str("\\`"),
                            '\\' => out.push_str("\\\\"),
                            '$' => out.push_str("\\$"),
                            _ => out.push(ch),
                        }
                    }
                }
                StringPart::Interpolation(expr) => {
                    out.push_str("${");
                    out.push_str(&self.lower_expr(expr));
                    out.push('}');
                }
            }
        }
        out.push('`');
        out
    }

    pub fn lower_when_expr(&self, subject: Option<&Expr>, branches: &[WhenBranch]) -> String {
        let subj_str = subject.map(|s| self.lower_expr(s));
        let mut fallback = "null".to_string();
        let mut cond_pairs: Vec<(String, String)> = Vec::new();

        for branch in branches {
            let body_js = lower_lambda_expr_body(&branch.body, self);
            if branch.is_else {
                fallback = body_js;
                continue;
            }
            let mut cond_parts = Vec::new();
            for cond in &branch.conditions {
                match cond {
                    WhenCond::Expr(c_expr) => {
                        let rhs = self.lower_expr(c_expr);
                        if let Some(subj) = &subj_str {
                            cond_parts.push(format!("({subj} === {rhs})"));
                        } else {
                            cond_parts.push(rhs);
                        }
                    }
                    WhenCond::In { negated, expr: in_expr } => {
                        let subj = subj_str.as_deref().unwrap_or("true");
                        cond_parts.push(self.lower_in_condition(subj, in_expr, *negated));
                    }
                    WhenCond::Is { negated, .. } => {
                        let subj = subj_str.as_deref().unwrap_or("true");
                        if *negated {
                            cond_parts.push(format!("({subj} == null)"));
                        } else {
                            cond_parts.push(format!("({subj} != null)"));
                        }
                    }
                }
            }
            if !cond_parts.is_empty() {
                cond_pairs.push((cond_parts.join(" || "), body_js));
            }
        }

        let mut acc = fallback;
        for (cond_js, val_js) in cond_pairs.into_iter().rev() {
            acc = format!("({cond_js} ? {val_js} : {acc})");
        }
        acc
    }

    pub fn inline_helper_decl_call(
        &self,
        helper: &crate::ast::FunDecl,
        args: &[crate::ast::CallArg],
    ) -> Option<String> {
        let depth = self.inline_stack.iter().filter(|n| *n == &helper.name).count();
        if depth >= 2 {
            return None;
        }
        let mut sub_ctx = self.clone();
        sub_ctx.inline_stack.push(helper.name.clone());
        for param in &helper.params {
            if let Some(def_expr) = &param.default_value {
                let js_val = self.lower_expr(def_expr);
                sub_ctx.local_vars.remove(&param.name);
                sub_ctx.aliases.insert(param.name.clone(), format!("({js_val})"));
                sub_ctx.expr_aliases.insert(param.name.clone(), def_expr.clone());
            }
        }
        let mut pos_idx = 0usize;
        for arg in args {
            let p_name_opt = if let Some(n) = &arg.name {
                Some(n.clone())
            } else {
                let p = helper.params.get(pos_idx).map(|p| p.name.clone());
                pos_idx += 1;
                p
            };
            if let Some(p_name) = p_name_opt {
                if let Some(iv) = crate::expr::const_fold::eval_const_int_with_ctx(&arg.value, self)
                {
                    sub_ctx.local_vars.remove(&p_name);
                    sub_ctx.aliases.insert(p_name.clone(), iv.to_string());
                    sub_ctx
                        .expr_aliases
                        .insert(p_name.clone(), Expr::IntLit(iv, crate::diag::Span::default()));
                    sub_ctx.int_vars.insert(p_name);
                } else {
                    let js_val = self.lower_expr(&arg.value);
                    sub_ctx.local_vars.remove(&p_name);
                    sub_ctx.aliases.insert(p_name.clone(), format!("({js_val})"));
                    sub_ctx.expr_aliases.insert(p_name, self.resolve_expr(&arg.value).clone());
                }
            }
        }
        if let Some(eb) = &helper.expr_body {
            if depth > 0 {
                return None;
            }
            return Some(format!("({})", sub_ctx.lower_expr(eb)));
        }
        if depth == 0 {
            return Some(format!("({})", lower_lambda_expr_body(&helper.body, &sub_ctx)));
        }
        let stripped = strip_recursive_guard_stmts(&helper.body, &helper.name)?;
        Some(format!("({})", lower_lambda_expr_body(&stripped, &sub_ctx)))
    }
}

pub fn strip_recursive_guard_stmts(stmts: &[Stmt], self_name: &str) -> Option<Vec<Stmt>> {
    let mut out = Vec::new();
    for s in stmts {
        if let Stmt::If { cond, then_branch, else_branch, .. } = s {
            if else_branch.is_empty()
                && !expr_prevents_inline(cond, self_name)
                && stmts_prevent_inline(then_branch, self_name)
            {
                // Skip this leading recursive guard (`if (s.startsWith("-")) return
                // -eval(s.drop(1))`)
                continue;
            }
        }
        out.push(s.clone());
    }
    if !out.is_empty() && !stmts_prevent_inline(&out, self_name) {
        Some(out)
    } else {
        None
    }
}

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
            _ => out.push(ch),
        }
    }
    out.push('\'');
    out
}

pub fn format_float(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

#[allow(dead_code)]
fn _keep_stmt_import(_: &Stmt) {}

/// Returns `true` if a non-`@Composable` helper `FunDecl` can be inlined directly as a
/// single expression by `ExprLowerContext::lower_expr`. Imperative or recursive helpers
/// (`for`/`while` loops, `try/catch`, `StringBuilder`, or self-calls) are emitted as JS
/// `function` declarations in TSX so `aether_compiler`'s `lower_helper_call` lowers them.
pub fn can_inline_helper_as_expr(func: &crate::ast::FunDecl) -> bool {
    if let Some(eb) = &func.expr_body {
        return !expr_prevents_inline(eb, &func.name);
    }
    if !stmts_prevent_inline(&func.body, &func.name) {
        return true;
    }
    // Also allow 1-step unrolling of leading recursive guard `if (...) return ...` statements
    // when the rest of the body is pure and non-recursive and no imperative constructs exist.
    !stmts_prevent_inline(&func.body, "")
        && strip_recursive_guard_stmts(&func.body, &func.name).is_some()
}

fn stmts_prevent_inline(stmts: &[Stmt], self_name: &str) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Prop(p) => {
            p.is_var || p.init.as_ref().is_some_and(|e| expr_prevents_inline(e, self_name))
        }
        Stmt::Assign { .. } | Stmt::For { .. } | Stmt::While { .. } | Stmt::LocalFun(_) => true,
        Stmt::If { cond, then_branch, else_branch, .. } => {
            expr_prevents_inline(cond, self_name)
                || stmts_prevent_inline(then_branch, self_name)
                || stmts_prevent_inline(else_branch, self_name)
        }
        Stmt::When { subject, branches, .. } => {
            subject.as_ref().is_some_and(|e| expr_prevents_inline(e, self_name))
                || branches.iter().any(|b| stmts_prevent_inline(&b.body, self_name))
        }
        Stmt::Return { value, .. } => {
            value.as_ref().is_some_and(|e| expr_prevents_inline(e, self_name))
        }
        Stmt::Expr(e) => expr_prevents_inline(e, self_name),
    })
}

fn expr_prevents_inline(expr: &Expr, self_name: &str) -> bool {
    match expr {
        Expr::TryExpr { .. } => true,
        Expr::Call { callee, args, trailing_lambda, .. } => {
            if let Expr::Ident(n, _) = callee.as_ref() {
                if n == self_name || n == "StringBuilder" {
                    return true;
                }
            }
            if let Expr::Member { name, .. } = callee.as_ref() {
                if name == "append" {
                    return true;
                }
            }
            expr_prevents_inline(callee, self_name)
                || args.iter().any(|a| expr_prevents_inline(&a.value, self_name))
                || trailing_lambda
                    .as_ref()
                    .is_some_and(|l| stmts_prevent_inline(&l.body, self_name))
        }
        Expr::Member { target, .. }
        | Expr::Unary { expr: target, .. }
        | Expr::TypeCast { expr: target, .. }
        | Expr::IsCheck { expr: target, .. } => expr_prevents_inline(target, self_name),
        Expr::Index { target, index, .. } => {
            expr_prevents_inline(target, self_name) || expr_prevents_inline(index, self_name)
        }
        Expr::Binary { left, right, .. } => {
            expr_prevents_inline(left, self_name) || expr_prevents_inline(right, self_name)
        }
        Expr::StringTemplate(parts, _) => parts.iter().any(|p| match p {
            StringPart::Interpolation(e) => expr_prevents_inline(e, self_name),
            StringPart::Literal(_) => false,
        }),
        Expr::Lambda(l) => stmts_prevent_inline(&l.body, self_name),
        Expr::IfExpr { cond, then_branch, else_branch, .. } => {
            expr_prevents_inline(cond, self_name)
                || stmts_prevent_inline(then_branch, self_name)
                || stmts_prevent_inline(else_branch, self_name)
        }
        Expr::WhenExpr { subject, branches, .. } => {
            subject.as_ref().is_some_and(|e| expr_prevents_inline(e, self_name))
                || branches.iter().any(|b| stmts_prevent_inline(&b.body, self_name))
        }
        _ => false,
    }
}

fn is_valid_js_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_' || first == '$') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

fn is_dotted_map_target(recv: &str) -> bool {
    // A plain (possibly dotted) identifier path such as `product`, `item`, `mcp.input`:
    // Kotlin maps lower to plain objects, so `m["key"]` and `m.key` read the same property.
    // Anything else (calls, indexes, literals) keeps the bracket form.
    !recv.is_empty() && recv.split('.').all(is_valid_js_ident)
}

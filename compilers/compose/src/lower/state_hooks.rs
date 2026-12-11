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

//! Extracts Compose state and resource hooks (`remember { mutableStateOf(...) }`,
//! `rememberState`, `rememberSaveable`, `rememberSessionState`,
//! `rememberStorageState`, `rememberPersistentState`, `rememberSystemState`,
//! `rememberExperiment`, `rememberRouter`, `LocalAetherSys.current`,
//! `rememberEntity`, `rememberEntitySet`, `rememberQuery`) and maps Kotlin
//! variable names to canonical TSX hooks and state keys.

use crate::ast::{CallArg, Expr, PropDecl, Stmt};
use crate::expr::ExprLowerContext;
use std::collections::{BTreeMap, BTreeSet};

/// `handle_vars` kind of a `rememberEntity` updater (`val (product, updateProduct) = ...`).
pub const ENTITY_UPDATE: &str = "entity_update";
/// `handle_vars` kind of a `rememberEntity` remover (the third destructured name).
pub const ENTITY_REMOVE: &str = "entity_remove";

/// Extracted hook and state metadata for a `@Composable` function body.
#[derive(Clone, Debug, Default)]
pub struct ExtractedHooks {
    pub needs_translation: bool,
    pub hook_lines: Vec<String>,
    pub derived_lines: Vec<String>,
    /// Canonical state keys (`count`, `bar1`, `a11yLog`, `username`, `todoList`, etc.).
    pub state_keys: BTreeSet<String>,
    /// Maps Kotlin variable name -> canonical state identifier in TSX (`bar1State` -> `bar1`).
    pub var_to_state_ident: BTreeMap<String, String>,
    /// Maps media/dialog/auth/notifications handle variable name -> `(kind, target_id_js)`.
    pub handle_vars: BTreeMap<String, (String, String)>,
    /// `remember { AnchoredDraggableState(...) }` states by name (§31.3).
    pub anchored: BTreeMap<String, crate::lower::gestures::AnchoredSpec>,
    /// `state.updateAnchors(DraggableAnchors { ... })` lambdas by state name, for anchored states
    /// whose anchors are multiples of the measured size (§31.3).
    pub size_anchors: crate::lower::gestures::AnchorUses,
    /// `TopAppBarDefaults.<x>ScrollBehavior()` values by name (§13): a `Scaffold` whose top bar
    /// passes one lowers to a collapsing header.
    pub top_bar_behaviors: BTreeMap<String, crate::lower::collapsing_header::TopBarBehavior>,
}

impl ExtractedHooks {
    /// Resolves the canonical TSX state identifier for a Kotlin variable or state key.
    pub fn resolve_state_ident<'a>(&'a self, name: &'a str) -> &'a str {
        if let Some(stripped) = name.strip_prefix("session.") {
            return stripped;
        }
        if let Some(stripped) = name.strip_prefix("storage.") {
            return stripped;
        }
        if let Some(mapped) = self.var_to_state_ident.get(name) {
            return mapped.as_str();
        }
        name
    }

    /// Returns the setter function name (`setCount`, `setBar1`, `setTodoList`) for `name`.
    pub fn setter_for(&self, name: &str) -> String {
        let ident = self.resolve_state_ident(name);
        format!("set{}", capitalize(ident))
    }
}

/// Returns `true` if `prop` is a hook or `Regex`/`LocalAetherSys` declaration that
/// should be hoisted to the top of the TSX component function.
pub fn is_hook_prop(prop: &PropDecl) -> bool {
    let Some(init) = &prop.init else {
        return false;
    };
    if let Expr::Member { target, name, .. } = init {
        if name == "current" {
            if let Expr::Ident(t_name, _) = target.as_ref() {
                if matches!(
                    t_name.as_str(),
                    "LocalAetherSys"
                        | "LocalConfiguration"
                        | "LocalContext"
                        | "LocalClipboardManager"
                        | "LocalHapticFeedback"
                        | "LocalFocusManager"
                        | "LocalUriHandler"
                ) {
                    return true;
                }
            }
        }
    }
    if let Expr::Call { callee, .. } = init {
        if let Expr::Ident(fn_name, _) = callee.as_ref() {
            if matches!(
                fn_name.as_str(),
                "rememberState"
                    | "rememberSessionState"
                    | "rememberSession"
                    | "rememberStorageState"
                    | "rememberPersistentState"
                    | "rememberStorage"
                    | "rememberSystemState"
                    | "rememberExperiment"
                    | "useExperiment"
                    | "rememberRouter"
                    | "rememberNavController"
                    | "useRouter"
                    | "remember"
                    | "rememberSaveable"
                    | "rememberEntity"
                    | "useEntity"
                    | "rememberEntitySet"
                    | "useEntitySet"
                    | "rememberQuery"
                    | "useQuery"
                    | "rememberVideo"
                    | "useVideo"
                    | "rememberAudio"
                    | "useAudio"
                    | "rememberAuth"
                    | "useAuth"
                    | "rememberNotifications"
                    | "useNotifications"
                    | "rememberDialog"
                    | "useDialog"
                    | "rememberTool"
                    | "useTool"
                    | "rememberMcpApp"
                    | "useMcpApp"
                    | "rememberDrawerState"
                    | "rememberInfiniteTransition"
                    | "rememberTextMeasurer"
                    | "rememberWebViewState"
                    | "rememberWebViewStateWithHTMLData"
                    | "animateFloatAsState"
                    | "animateDpAsState"
                    | "animateIntAsState"
                    | "animateColorAsState"
                    | "animateSizeAsState"
                    | "animateOffsetAsState"
                    | "Regex"
            ) {
                return true;
            }
        } else if let Expr::Member { name, .. } = callee.as_ref() {
            if matches!(name.as_str(), "animateFloat" | "animateColor" | "animateValue") {
                return true;
            }
        }
    }
    false
}

/// Recursively walks `stmts` (including trailing lambdas of composable containers)
/// to hoist all hook declarations (`remember*`, `use*`, `LocalAetherSys.current`)
/// to `hooks` and bind top-level aliases in `ctx`.
pub fn extract_hooks_from_stmts(
    stmts: &[Stmt],
    ctx: &mut ExprLowerContext,
    hooks: &mut ExtractedHooks,
    mut top_level: bool,
) {
    let is_root = top_level;
    if is_root {
        crate::lower::gestures::collect_update_anchors(stmts, &mut hooks.size_anchors);
    }
    for stmt in stmts {
        if top_level
            && crate::lower::components::try_apply_composable_local_mutation(stmt, ctx, hooks)
        {
            continue;
        }
        match stmt {
            Stmt::Prop(prop) => {
                let is_mutable_local = prop.is_var
                    || (prop.init.as_ref().is_some_and(is_mutable_collection_init)
                        && stmts_mutate_composable_local(stmts, &prop.name));
                if is_hook_prop(prop) || (top_level && !is_mutable_local) {
                    process_composable_prop(prop, ctx, hooks);
                } else if let Some(init) = &prop.init {
                    let val_js = ctx.lower_expr(init);
                    if !prop.destructured_names.is_empty() {
                        ctx.bind_destructured_prop(&prop.destructured_names, init, &val_js);
                    } else {
                        ctx.local_vars.remove(&prop.name);
                        ctx.aliases.insert(prop.name.clone(), val_js);
                        ctx.expr_aliases.insert(prop.name.clone(), ctx.resolve_expr(init).clone());
                        if ctx.is_list_expr(init) {
                            ctx.list_vars.insert(prop.name.clone());
                        }
                        if ctx.is_int_expr(init) {
                            ctx.int_vars.insert(prop.name.clone());
                        } else {
                            ctx.int_vars.remove(&prop.name);
                        }
                    }
                }
            }
            Stmt::LocalFun(f) => {
                if f.is_composable() {
                    ctx.composable_helpers.insert(f.name.clone(), f.clone());
                } else {
                    ctx.helper_funs.insert(f.name.clone(), f.clone());
                }
            }
            Stmt::Expr(expr) => {
                if !process_composable_expr_stmt(expr, ctx, hooks) {
                    if let Expr::Call { args, trailing_lambda, .. } = expr {
                        for arg in args {
                            let is_non_composable_arg = matches!(
                                arg.name.as_deref(),
                                Some(n)
                                    if n.starts_with("on")
                                        || matches!(
                                            n,
                                            "factory"
                                                | "update"
                                                | "execute"
                                                | "key"
                                                | "contentType"
                                        )
                            );
                            if !is_non_composable_arg {
                                if let Expr::Lambda(arg_lam) = &arg.value {
                                    extract_hooks_from_stmts(&arg_lam.body, ctx, hooks, false);
                                }
                            }
                        }
                        if let Some(tl) = trailing_lambda {
                            extract_hooks_from_stmts(&tl.body, ctx, hooks, false);
                        }
                    }
                }
            }
            Stmt::If { then_branch, else_branch, .. } => {
                if else_branch.is_empty()
                    && matches!(then_branch.last(), Some(Stmt::Return { value: None, .. }))
                {
                    top_level = false;
                }
                extract_hooks_from_stmts(then_branch, ctx, hooks, false);
                extract_hooks_from_stmts(else_branch, ctx, hooks, false);
            }
            Stmt::When { branches, .. } => {
                for b in branches {
                    extract_hooks_from_stmts(&b.body, ctx, hooks, false);
                }
            }
            _ => {}
        }
    }
    if is_root && hooks.handle_vars.values().any(|(k, _)| k == "focus_requester") {
        resolve_focus_requester_targets(stmts, ctx, hooks);
    }
    if is_root && !ctx.exo_players.is_empty() {
        resolve_exo_player_targets_and_hooks(stmts, ctx, hooks);
    }
}

fn resolve_focus_requester_targets(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
    hooks: &mut ExtractedHooks,
) {
    for stmt in stmts {
        match stmt {
            Stmt::Prop(p) => {
                if let Some(init) = &p.init {
                    scan_expr_for_focus_requester(init, ctx, hooks);
                }
            }
            Stmt::Expr(e) => scan_expr_for_focus_requester(e, ctx, hooks),
            Stmt::If { cond, then_branch, else_branch, .. } => {
                scan_expr_for_focus_requester(cond, ctx, hooks);
                resolve_focus_requester_targets(then_branch, ctx, hooks);
                resolve_focus_requester_targets(else_branch, ctx, hooks);
            }
            Stmt::When { subject, branches, .. } => {
                if let Some(s) = subject {
                    scan_expr_for_focus_requester(s, ctx, hooks);
                }
                for b in branches {
                    resolve_focus_requester_targets(&b.body, ctx, hooks);
                }
            }
            Stmt::For { iterable, body, .. } => {
                scan_expr_for_focus_requester(iterable, ctx, hooks);
                resolve_focus_requester_targets(body, ctx, hooks);
            }
            Stmt::While { cond, body, .. } => {
                scan_expr_for_focus_requester(cond, ctx, hooks);
                resolve_focus_requester_targets(body, ctx, hooks);
            }
            _ => {}
        }
    }
}

fn scan_expr_for_focus_requester(expr: &Expr, ctx: &ExprLowerContext, hooks: &mut ExtractedHooks) {
    if crate::lower::modifiers::is_modifier_expr(expr, ctx) {
        let mut fr_var: Option<String> = None;
        let mut explicit_id: Option<String> = None;
        collect_modifier_focus_and_id(expr, ctx, &mut fr_var, &mut explicit_id);
        if let (Some(var), Some(id_js)) = (fr_var, explicit_id) {
            if hooks.handle_vars.get(&var).is_some_and(|(k, _)| k == "focus_requester") {
                hooks.handle_vars.insert(var, ("focus_requester".to_string(), id_js));
            }
        }
        return;
    }
    match expr {
        Expr::Call { callee, args, trailing_lambda, .. } => {
            scan_expr_for_focus_requester(callee, ctx, hooks);
            for arg in args {
                scan_expr_for_focus_requester(&arg.value, ctx, hooks);
            }
            if let Some(tl) = trailing_lambda {
                resolve_focus_requester_targets(&tl.body, ctx, hooks);
            }
        }
        Expr::Member { target, .. } | Expr::Unary { expr: target, .. } => {
            scan_expr_for_focus_requester(target, ctx, hooks);
        }
        Expr::Lambda(tl) => resolve_focus_requester_targets(&tl.body, ctx, hooks),
        Expr::IfExpr { cond, then_branch, else_branch, .. } => {
            scan_expr_for_focus_requester(cond, ctx, hooks);
            resolve_focus_requester_targets(then_branch, ctx, hooks);
            resolve_focus_requester_targets(else_branch, ctx, hooks);
        }
        Expr::WhenExpr { subject, branches, .. } => {
            if let Some(s) = subject {
                scan_expr_for_focus_requester(s, ctx, hooks);
            }
            for b in branches {
                resolve_focus_requester_targets(&b.body, ctx, hooks);
            }
        }
        _ => {}
    }
}

fn collect_modifier_focus_and_id(
    expr: &Expr,
    ctx: &ExprLowerContext,
    fr_var: &mut Option<String>,
    explicit_id: &mut Option<String>,
) {
    let resolved = ctx.resolve_expr(expr);
    if let Expr::Call { callee, args, .. } = resolved {
        match callee.as_ref() {
            Expr::Member { target, name, .. } => {
                collect_modifier_focus_and_id(target, ctx, fr_var, explicit_id);
                if name == "then" {
                    if let Some(first) = args.first() {
                        collect_modifier_focus_and_id(&first.value, ctx, fr_var, explicit_id);
                    }
                } else if name == "focusRequester" {
                    if let Some(first) = args.first() {
                        if let Expr::Ident(v, _) = ctx.resolve_expr(&first.value) {
                            *fr_var = Some(v.clone());
                        }
                    }
                } else if name == "id" {
                    if let Some(first) = args.first() {
                        *explicit_id = Some(ctx.lower_expr(&first.value));
                    }
                }
            }
            Expr::Ident(name, _) => {
                if name == "focusRequester" {
                    if let Some(first) = args.first() {
                        if let Expr::Ident(v, _) = ctx.resolve_expr(&first.value) {
                            *fr_var = Some(v.clone());
                        }
                    }
                } else if name == "id" {
                    if let Some(first) = args.first() {
                        *explicit_id = Some(ctx.lower_expr(&first.value));
                    }
                }
            }
            _ => {}
        }
    }
}

/// Processes a `PropDecl` inside a `@Composable` function body, updating `ctx`
/// and `hooks`. Returns `true` if the statement was consumed as a hook or local `val`.
pub fn process_composable_prop(
    prop: &PropDecl,
    ctx: &mut ExprLowerContext,
    hooks: &mut ExtractedHooks,
) -> bool {
    let Some(init) = &prop.init else {
        return true;
    };

    // 1. `val sys = LocalAetherSys.current` or `val config = LocalConfiguration.current`
    if let Expr::Member { target, name, .. } = init {
        if name == "current" {
            if let Expr::Ident(t_name, _) = target.as_ref() {
                if t_name == "LocalAetherSys" {
                    hooks.needs_translation = true;
                    ctx.aliases.insert(prop.name.clone(), "__aether_sys__".to_string());
                    return true;
                }
                if t_name == "LocalConfiguration" {
                    ctx.aliases.insert(
                        format!("{}.screenWidthDp", prop.name),
                        "__ae_viewportWidth".to_string(),
                    );
                    ctx.aliases.insert(
                        format!("{}.screenHeightDp", prop.name),
                        "__ae_viewportHeight".to_string(),
                    );
                    return true;
                }
                if t_name == "LocalContext" {
                    return true;
                }
                let local_kind = match t_name.as_str() {
                    "LocalClipboardManager" => Some("clipboard_manager"),
                    "LocalHapticFeedback" => Some("haptic_feedback"),
                    "LocalFocusManager" => Some("focus_manager"),
                    "LocalUriHandler" => Some("uri_handler"),
                    _ => None,
                };
                if let Some(kind) = local_kind {
                    hooks.handle_vars.insert(prop.name.clone(), (kind.to_string(), String::new()));
                    return true;
                }
            }
        }
    }

    // 2. `val scrollBehavior = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()` (§13).
    if let Some(spec) = crate::lower::collapsing_header::scroll_behavior(init) {
        crate::lower::collapsing_header::declare_scroll_behavior(&prop.name, spec, ctx, hooks);
        return true;
    }

    // 3. Call-based hooks
    if let Expr::Call { callee, args, trailing_lambda, .. } = init {
        if let Expr::Ident(fn_name, _) = callee.as_ref() {
            match fn_name.as_str() {
                "rememberState" => {
                    let (key, init_js) = extract_keyed_state_args(&prop.name, args, ctx);
                    let setter = format!("set{}", capitalize(&key));
                    hooks
                        .hook_lines
                        .push(format!("  const [{key}, {setter}] = useState({init_js});"));
                    hooks.state_keys.insert(key.clone());
                    hooks.var_to_state_ident.insert(prop.name.clone(), key.clone());
                    if init_js.starts_with('[') {
                        ctx.list_vars.insert(key.clone());
                        ctx.list_vars.insert(prop.name.clone());
                    }
                    if args.last().is_some_and(|a| ctx.is_int_expr(&a.value)) {
                        ctx.int_vars.insert(key.clone());
                        ctx.int_vars.insert(prop.name.clone());
                    }
                    if prop.name != key {
                        ctx.aliases.insert(prop.name.clone(), key);
                    }
                    return true;
                }
                "rememberSessionState" | "rememberSession" => {
                    let (key, init_js) = if fn_name == "rememberSessionState"
                        && args.len() == 1
                        && matches!(&args[0].value, Expr::StringLit(..))
                    {
                        let Expr::StringLit(k, _) = &args[0].value else { unreachable!() };
                        (k.clone(), String::new())
                    } else {
                        let (k, ij) = extract_keyed_state_args(&prop.name, args, ctx);
                        (k, if ij == "null" { String::new() } else { ij })
                    };
                    let clean_key = key.strip_prefix("session.").unwrap_or(&key).to_string();
                    let setter = format!("set{}", capitalize(&clean_key));
                    hooks
                        .hook_lines
                        .push(format!("  const [{clean_key}, {setter}] = useSession({init_js});"));
                    hooks.state_keys.insert(clean_key.clone());
                    hooks.var_to_state_ident.insert(prop.name.clone(), clean_key.clone());
                    if init_js.starts_with('[') {
                        ctx.list_vars.insert(clean_key.clone());
                        ctx.list_vars.insert(prop.name.clone());
                    }
                    if args.len() >= 2 && args.last().is_some_and(|a| ctx.is_int_expr(&a.value)) {
                        ctx.int_vars.insert(clean_key.clone());
                        ctx.int_vars.insert(prop.name.clone());
                    }
                    if prop.name != clean_key {
                        ctx.aliases.insert(prop.name.clone(), clean_key);
                    }
                    return true;
                }
                "rememberStorageState" | "rememberPersistentState" | "rememberStorage" => {
                    let (key, init_js) = if matches!(
                        fn_name.as_str(),
                        "rememberStorageState" | "rememberPersistentState"
                    ) && args.len() == 1
                        && matches!(&args[0].value, Expr::StringLit(..))
                    {
                        let Expr::StringLit(k, _) = &args[0].value else { unreachable!() };
                        (k.clone(), String::new())
                    } else {
                        let (k, ij) = extract_keyed_state_args(&prop.name, args, ctx);
                        (k, if ij == "null" { String::new() } else { ij })
                    };
                    let clean_key = key.strip_prefix("storage.").unwrap_or(&key).to_string();
                    let setter = format!("set{}", capitalize(&clean_key));
                    hooks
                        .hook_lines
                        .push(format!("  const [{clean_key}, {setter}] = useStorage({init_js});"));
                    hooks.state_keys.insert(clean_key.clone());
                    hooks.var_to_state_ident.insert(prop.name.clone(), clean_key.clone());
                    if init_js.starts_with('[') {
                        ctx.list_vars.insert(clean_key.clone());
                        ctx.list_vars.insert(prop.name.clone());
                    }
                    if args.len() >= 2 && args.last().is_some_and(|a| ctx.is_int_expr(&a.value)) {
                        ctx.int_vars.insert(clean_key.clone());
                        ctx.int_vars.insert(prop.name.clone());
                    }
                    if prop.name != clean_key {
                        ctx.aliases.insert(prop.name.clone(), clean_key);
                    }
                    return true;
                }
                "rememberSystemState" => {
                    let sys_key = args
                        .first()
                        .and_then(|a| match &a.value {
                            Expr::StringLit(s, _) => Some(s.clone()),
                            _ => None,
                        })
                        .unwrap_or_else(|| prop.name.clone());
                    if sys_key == "theme" {
                        hooks.hook_lines.push(format!("  const {} = useTheme();", prop.name));
                        ctx.local_vars.insert(prop.name.clone());
                        ctx.top_level_derived_vars.insert(prop.name.clone());
                    } else {
                        ctx.aliases.insert(prop.name.clone(), format!("Aether.sys.{sys_key}"));
                    }
                    return true;
                }
                "rememberExperiment" | "useExperiment" => {
                    let flag = args
                        .first()
                        .and_then(|a| match &a.value {
                            Expr::StringLit(s, _) => Some(s.clone()),
                            _ => None,
                        })
                        .unwrap_or_else(|| prop.name.clone());
                    let def_part = args
                        .get(1)
                        .map(|a| format!(", {}", ctx.lower_expr(&a.value)))
                        .unwrap_or_default();
                    hooks.hook_lines.push(format!(
                        "  const {} = useExperiment('{flag}'{def_part});",
                        prop.name
                    ));
                    return true;
                }
                "rememberRouter" | "useRouter" | "rememberNavController" => {
                    hooks.hook_lines.push(format!("  const {} = useRouter();", prop.name));
                    hooks
                        .handle_vars
                        .insert(prop.name.clone(), ("router".to_string(), String::new()));
                    return true;
                }
                "remember" | "rememberSaveable" => {
                    // `remember { derivedStateOf { block } }` (usually `val x by ...`) is the
                    // block's value, recomputed when the state it reads changes: lower it like
                    // `remember { block }`, a derived value of the render.
                    let derived_lambda = trailing_lambda.as_deref().and_then(|tl| match tl.body.as_slice() {
                        [Stmt::Expr(Expr::Call { callee, trailing_lambda: Some(inner), .. })]
                            if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "derivedStateOf") =>
                        {
                            Some(inner.as_ref())
                        }
                        _ => None,
                    });
                    let trailing_lambda = derived_lambda.or(trailing_lambda.as_deref());
                    if let Some(tl) = trailing_lambda {
                        let size_anchors = hooks.size_anchors.anchors.get(&prop.name).cloned();
                        if let Some(spec) = crate::lower::gestures::anchored_state(
                            &tl.body,
                            ctx,
                            size_anchors.as_ref(),
                        )
                        .filter(|s| hooks.size_anchors.axis_matches(&prop.name, s))
                        {
                            crate::lower::gestures::declare_anchored_state(
                                &prop.name, &spec, ctx, hooks,
                            );
                            return true;
                        }
                        if let Some(exo_spec) =
                            try_parse_exo_player_remember(&tl.body, &prop.name, ctx)
                        {
                            ctx.exo_players.insert(prop.name.clone(), exo_spec);
                            return true;
                        }
                        if let Some(Stmt::Expr(inner_expr)) = tl.body.last() {
                            if tl.body.len() == 1
                                && crate::lower::code_scanner::is_get_client_call(inner_expr)
                            {
                                hooks.handle_vars.insert(
                                    prop.name.clone(),
                                    (
                                        crate::lower::code_scanner::CODE_SCANNER_HANDLE.to_string(),
                                        String::new(),
                                    ),
                                );
                                return true;
                            }
                            if tl.body.len() == 1 {
                                let is_focus_requester = matches!(
                                    inner_expr,
                                    Expr::Call { callee, .. }
                                        if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "FocusRequester")
                                ) || matches!(
                                    inner_expr,
                                    Expr::Ident(n, _) if n == "FocusRequester"
                                );
                                if is_focus_requester {
                                    hooks.handle_vars.insert(
                                        prop.name.clone(),
                                        (
                                            "focus_requester".to_string(),
                                            crate::expr::quote_js_string(&format!(
                                                "focus_{}",
                                                prop.name
                                            )),
                                        ),
                                    );
                                    return true;
                                }
                                if let Some((is_regex, is_int, val_or_pat)) =
                                    inspect_remember_lambda_expr(inner_expr, ctx)
                                {
                                    if is_regex {
                                        ctx.regex_vars.insert(prop.name.clone(), val_or_pat);
                                        return true;
                                    }
                                    let key = prop.name.clone();
                                    let is_list_init = val_or_pat.starts_with('[')
                                        || matches!(
                                            inner_expr,
                                            Expr::Call { args, .. }
                                                if args.first().is_some_and(|a| ctx.is_list_expr(&a.value))
                                        );
                                    if is_list_init {
                                        ctx.list_vars.insert(key.clone());
                                    }
                                    if is_int {
                                        ctx.int_vars.insert(key.clone());
                                    } else {
                                        ctx.int_vars.remove(&key);
                                    }
                                    let setter = format!("set{}", capitalize(&key));
                                    hooks.hook_lines.push(format!(
                                        "  const [{key}, {setter}] = useState({val_or_pat});"
                                    ));
                                    hooks.state_keys.insert(key.clone());
                                    hooks.var_to_state_ident.insert(key.clone(), key);
                                    return true;
                                }
                            }
                            // Non-state `remember { expr }` caches a plain expression or block
                            let rhs_js = if tl.body.len() == 1 {
                                ctx.lower_expr(inner_expr)
                            } else {
                                lower_remember_block_js(&tl.body, ctx)
                            };
                            ctx.local_vars.insert(prop.name.clone());
                            ctx.top_level_derived_vars.insert(prop.name.clone());
                            ctx.derived_js_inits.insert(prop.name.clone(), rhs_js.clone());
                            if tl.body.len() == 1 {
                                ctx.expr_aliases.insert(
                                    prop.name.clone(),
                                    ctx.resolve_expr(inner_expr).clone(),
                                );
                            }
                            if (tl.body.len() == 1 && ctx.is_list_expr(inner_expr))
                                || rhs_js.starts_with('[')
                                || rhs_js.trim_start_matches('(').starts_with('[')
                            {
                                ctx.list_vars.insert(prop.name.clone());
                            }
                            if ctx.is_int_expr(inner_expr) {
                                ctx.int_vars.insert(prop.name.clone());
                            } else {
                                ctx.int_vars.remove(&prop.name);
                            }
                            hooks.derived_lines.push(format!("  const {} = {rhs_js};", prop.name));
                            return true;
                        }
                        // A block whose value is an `if` / `when` statement
                        // (`remember(apy, adjusted) { if (adjusted) apy - 2.5f else apy }`).
                        if !tl.body.is_empty() {
                            let rhs_js = lower_remember_block_js(&tl.body, ctx);
                            ctx.local_vars.insert(prop.name.clone());
                            ctx.top_level_derived_vars.insert(prop.name.clone());
                            ctx.derived_js_inits.insert(prop.name.clone(), rhs_js.clone());
                            ctx.int_vars.remove(&prop.name);
                            hooks.derived_lines.push(format!("  const {} = {rhs_js};", prop.name));
                            return true;
                        }
                    }
                }
                "rememberEntity" | "useEntity" => {
                    let entity_type = args
                        .first()
                        .and_then(|a| match &a.value {
                            Expr::StringLit(s, _) => Some(s.clone()),
                            _ => None,
                        })
                        .unwrap_or_else(|| "item".to_string());
                    let id_js = args
                        .get(1)
                        .map(|a| ctx.lower_expr(&a.value))
                        .unwrap_or_else(|| "'default'".to_string());
                    if prop.destructured_names.len() >= 3 {
                        let v_name = &prop.destructured_names[0];
                        let u_name = &prop.destructured_names[1];
                        let r_name = &prop.destructured_names[2];
                        hooks.hook_lines.push(format!(
                            "  const [{v_name}, {u_name}, {r_name}] = useEntity('{entity_type}', {id_js});"
                        ));
                        hooks
                            .handle_vars
                            .insert(u_name.clone(), (ENTITY_UPDATE.to_string(), String::new()));
                        hooks
                            .handle_vars
                            .insert(r_name.clone(), (ENTITY_REMOVE.to_string(), String::new()));
                    } else if prop.destructured_names.len() >= 2 {
                        let v_name = &prop.destructured_names[0];
                        let u_name = &prop.destructured_names[1];
                        hooks.hook_lines.push(format!(
                            "  const [{v_name}, {u_name}] = useEntity('{entity_type}', {id_js});"
                        ));
                        hooks
                            .handle_vars
                            .insert(u_name.clone(), (ENTITY_UPDATE.to_string(), String::new()));
                    } else {
                        let v_name = &prop.name;
                        let u_name = format!("update{}", capitalize(v_name));
                        hooks.hook_lines.push(format!(
                            "  const [{v_name}, {u_name}] = useEntity('{entity_type}', {id_js});"
                        ));
                        hooks
                            .handle_vars
                            .insert(u_name, (ENTITY_UPDATE.to_string(), String::new()));
                    }
                    return true;
                }
                "rememberEntitySet" | "useEntitySet" => {
                    emit_entity_set_hook(Some(prop), args, ctx, hooks);
                    return true;
                }
                "rememberQuery" | "useQuery" => {
                    let id_str = args
                        .first()
                        .and_then(|a| match &a.value {
                            Expr::StringLit(s, _) => Some(s.clone()),
                            _ => None,
                        })
                        .unwrap_or_else(|| prop.name.clone());
                    let url_js = args
                        .get(1)
                        .map(|a| ctx.lower_expr(&a.value))
                        .unwrap_or_else(|| "''".to_string());
                    let first_var = prop
                        .destructured_names
                        .first()
                        .map(String::as_str)
                        .unwrap_or(prop.name.as_str());
                    ctx.query_vars.insert(first_var.to_string(), id_str.clone());
                    // The rows bind under the query id; a differently named data variable
                    // (`val (rows, meta) = rememberQuery("feed", ...)`) reads them.
                    if first_var != id_str {
                        ctx.aliases.insert(first_var.to_string(), id_str.clone());
                    }
                    // A named status (`val (feed, feedMeta) = ...`): `feedMeta.loading`,
                    // `feedMeta.error` and `feedMeta.refetch()` read the status bindings.
                    let meta_var = prop
                        .destructured_names
                        .get(1)
                        .filter(|m| !m.is_empty() && m.as_str() != "_")
                        .cloned();
                    let status = if let Some(meta) = meta_var {
                        for member in ["loading", "error", "refetch"] {
                            ctx.aliases
                                .insert(format!("{meta}.{member}"), format!("{id_str}_{member}"));
                        }
                        format!(
                            "{{loading: {id_str}_loading, error: {id_str}_error, refetch: {id_str}_refetch}}"
                        )
                    } else {
                        format!("{{loading: {id_str}_loading, error: {id_str}_error}}")
                    };
                    hooks.hook_lines.push(format!(
                        "  const [{id_str}, {status}] = useQuery('{id_str}', {url_js});"
                    ));
                    return true;
                }
                "Regex" => {
                    if let Some(first) = args.first() {
                        if let Expr::StringLit(pat, _) = &first.value {
                            ctx.regex_vars.insert(prop.name.clone(), pat.clone());
                            return true;
                        }
                    }
                }
                "rememberVideo" | "useVideo" | "rememberAudio" | "useAudio" => {
                    let target_id = args
                        .first()
                        .map(|a| ctx.lower_expr(&a.value))
                        .unwrap_or_else(|| "''".to_string());
                    let hook_fn = if fn_name.contains("Audio") { "useAudio" } else { "useVideo" };
                    hooks
                        .hook_lines
                        .push(format!("  const {} = {hook_fn}({target_id});", prop.name));
                    hooks.handle_vars.insert(prop.name.clone(), ("media".to_string(), target_id));
                    return true;
                }
                // Scroll-linked state (STATE_SEMANTICS.md §13): `scrollState.value` (and a lazy
                // list's `firstVisibleItemScrollOffset`) reads the offset the scroll view writes
                // once per frame.
                "rememberScrollState" | "rememberLazyListState" => {
                    let key = prop.name.clone();
                    let offset = format!("{key}Offset");
                    hooks.hook_lines.push(format!("  const {offset} = useScrollOffset('{key}');"));
                    hooks
                        .handle_vars
                        .insert(key.clone(), ("scroll_state".to_string(), key.clone()));
                    for member in ["value", "firstVisibleItemScrollOffset"] {
                        ctx.aliases.insert(format!("{key}.{member}"), offset.clone());
                    }
                    return true;
                }
                "rememberDialog" | "useDialog" => {
                    let target_id = args
                        .first()
                        .map(|a| ctx.lower_expr(&a.value))
                        .unwrap_or_else(|| "''".to_string());
                    hooks.handle_vars.insert(prop.name.clone(), ("dialog".to_string(), target_id));
                    return true;
                }
                "rememberDrawerState" => {
                    let key = prop.name.clone();
                    let init_open = args
                        .first()
                        .map(|a| match &a.value {
                            Expr::Member { name, .. } if name == "Open" => "true".to_string(),
                            Expr::Member { name, .. } if name == "Closed" => "false".to_string(),
                            other => ctx.lower_expr(other),
                        })
                        .unwrap_or_else(|| "false".to_string());
                    let setter = format!("set{}", capitalize(&key));
                    hooks
                        .hook_lines
                        .push(format!("  const [{key}, {setter}] = useState({init_open});"));
                    hooks.state_keys.insert(key.clone());
                    hooks.var_to_state_ident.insert(key.clone(), key.clone());
                    hooks
                        .handle_vars
                        .insert(key.clone(), ("drawer_state".to_string(), key.clone()));
                    ctx.aliases.insert(format!("{key}.isOpen"), key.clone());
                    ctx.aliases.insert(format!("{key}.isClosed"), format!("!({key})"));
                    ctx.aliases.insert(format!("{key}.currentValue"), key);
                    return true;
                }
                "rememberInfiniteTransition" => {
                    hooks.handle_vars.insert(
                        prop.name.clone(),
                        ("infinite_transition".to_string(), String::new()),
                    );
                    return true;
                }
                "rememberTextMeasurer" => {
                    hooks
                        .handle_vars
                        .insert(prop.name.clone(), ("text_measurer".to_string(), String::new()));
                    return true;
                }
                "rememberWebViewState" | "rememberWebViewStateWithHTMLData" => {
                    ctx.expr_aliases.insert(prop.name.clone(), init.clone());
                    return true;
                }
                "animateFloatAsState"
                | "animateDpAsState"
                | "animateIntAsState"
                | "animateColorAsState"
                | "animateSizeAsState"
                | "animateOffsetAsState" => {
                    if let Some(target_expr) =
                        crate::lower::styles::find_arg(args, "targetValue", Some(0))
                    {
                        let resolved = ctx.resolve_expr(target_expr).clone();
                        let rhs_js = if fn_name == "animateColorAsState" {
                            crate::lower::styles::lower_color_style_val(&resolved, ctx)
                        } else if fn_name == "animateDpAsState" {
                            crate::lower::styles::lower_dimension_style_val(&resolved, ctx)
                        } else {
                            ctx.lower_expr(&resolved)
                        };
                        ctx.local_vars.remove(&prop.name);
                        ctx.top_level_derived_vars.insert(prop.name.clone());
                        ctx.derived_js_inits.insert(prop.name.clone(), rhs_js.clone());
                        ctx.aliases.insert(prop.name.clone(), rhs_js);
                        ctx.expr_aliases.insert(prop.name.clone(), resolved.clone());
                        // The value lowers to its target; its spec becomes the transition of
                        // the modifiers that read it (STATE_SEMANTICS.md §17, §30).
                        match crate::lower::motion::motion_of_animate_call(args, ctx) {
                            Some(m) => {
                                ctx.animated_values.insert(prop.name.clone(), m);
                            }
                            None => {
                                ctx.animated_values.remove(&prop.name);
                            }
                        }
                        if fn_name == "animateIntAsState" || ctx.is_int_expr(&resolved) {
                            ctx.int_vars.insert(prop.name.clone());
                        } else {
                            ctx.int_vars.remove(&prop.name);
                        }
                    }
                    return true;
                }
                "rememberAuth" | "useAuth" => {
                    if !prop.destructured_names.is_empty() {
                        let keys = ["status", "account", "accounts"];
                        let mut bindings = Vec::new();
                        for (idx, var_name) in prop.destructured_names.iter().enumerate() {
                            if let Some(k) = keys.get(idx) {
                                bindings.push(format!("{k}: {var_name}"));
                            }
                        }
                        hooks
                            .hook_lines
                            .push(format!("  const {{{}}} = useAuth();", bindings.join(", ")));
                    } else {
                        hooks.hook_lines.push(format!("  const {} = useAuth();", prop.name));
                    }
                    hooks
                        .handle_vars
                        .insert(prop.name.clone(), ("auth".to_string(), String::new()));
                    return true;
                }
                "rememberNotifications" | "useNotifications" => {
                    if !prop.destructured_names.is_empty() {
                        let keys = ["permission", "registered"];
                        let mut bindings = Vec::new();
                        for (idx, var_name) in prop.destructured_names.iter().enumerate() {
                            if let Some(k) = keys.get(idx) {
                                bindings.push(format!("{k}: {var_name}"));
                            }
                        }
                        hooks.hook_lines.push(format!(
                            "  const {{{}}} = useNotifications();",
                            bindings.join(", ")
                        ));
                    } else {
                        hooks
                            .hook_lines
                            .push(format!("  const {} = useNotifications();", prop.name));
                    }
                    hooks
                        .handle_vars
                        .insert(prop.name.clone(), ("notifications".to_string(), String::new()));
                    return true;
                }
                "rememberTool" | "useTool" => {
                    emit_tool_hook(args, trailing_lambda.as_deref(), ctx, hooks);
                    return true;
                }
                "rememberMcpApp" | "useMcpApp" => {
                    if !prop.destructured_names.is_empty() {
                        let keys = [
                            "input",
                            "result",
                            "hostContext",
                            "active",
                            "isStreaming",
                            "cancelled",
                        ];
                        for (idx, var_name) in prop.destructured_names.iter().enumerate() {
                            if let Some(k) = keys.get(idx) {
                                ctx.aliases.insert(var_name.clone(), format!("mcp.{k}"));
                            }
                        }
                    } else if !prop.name.is_empty() && prop.name != "_" && prop.name != "mcp" {
                        ctx.aliases.insert(prop.name.clone(), "mcp".to_string());
                    }
                    return true;
                }
                _ => {}
            }
        } else if let Expr::Member { name, .. } = callee.as_ref() {
            if matches!(name.as_str(), "animateFloat" | "animateColor" | "animateValue") {
                if let Some(spec) = parse_infinite_anim_spec(name, args, ctx) {
                    ctx.aliases.insert(prop.name.clone(), spec.initial_value.clone());
                    ctx.infinite_anims.insert(prop.name.clone(), spec);
                    return true;
                }
            }
        }
    }

    // 3. Local lambda helper (`val onDrop = { col: Int -> ... }`), local `Modifier`, or pure
    //    Compose AST builder (`buildAnnotatedString`, `TextStyle`, `SpanStyle`, `TextLinkStyles`,
    //    `LinkAnnotation.*`, `textMeasurer.measure(...)`)
    if matches!(init, Expr::Lambda(_))
        || crate::lower::modifiers::is_modifier_expr(init, ctx)
        || is_pure_ast_alias_init(init, hooks)
    {
        ctx.top_level_derived_vars.insert(prop.name.clone());
        ctx.expr_aliases.insert(prop.name.clone(), ctx.resolve_expr(init).clone());
        return true;
    }

    // 4. Derived local variable (`val isDark = theme.eq("dark")`)
    let rhs_js = ctx.lower_expr(init);
    if !prop.destructured_names.is_empty() {
        ctx.bind_destructured_prop(&prop.destructured_names, init, &rhs_js);
        return true;
    }
    ctx.local_vars.insert(prop.name.clone());
    ctx.top_level_derived_vars.insert(prop.name.clone());
    ctx.derived_js_inits.insert(prop.name.clone(), rhs_js.clone());
    ctx.expr_aliases.insert(prop.name.clone(), ctx.resolve_expr(init).clone());
    if ctx.is_list_expr(init) {
        ctx.list_vars.insert(prop.name.clone());
    }
    if ctx.is_int_expr(init) {
        ctx.int_vars.insert(prop.name.clone());
    } else {
        ctx.int_vars.remove(&prop.name);
    }
    hooks.derived_lines.push(format!("  const {} = {rhs_js};", prop.name));
    true
}

/// Processes a standalone expression statement in a `@Composable` body if it is
/// a hook declaration (`rememberEntitySet(...)`, `useEntitySet(...)`).
pub fn process_composable_expr_stmt(
    expr: &Expr,
    ctx: &mut ExprLowerContext,
    hooks: &mut ExtractedHooks,
) -> bool {
    if let Expr::Call { callee, args, trailing_lambda, .. } = expr {
        if let Expr::Ident(fn_name, _) = callee.as_ref() {
            if matches!(fn_name.as_str(), "rememberEntitySet" | "useEntitySet") {
                emit_entity_set_hook(None, args, ctx, hooks);
                return true;
            }
            if matches!(fn_name.as_str(), "rememberTool" | "useTool") {
                emit_tool_hook(args, trailing_lambda.as_deref(), ctx, hooks);
                return true;
            }
            if matches!(fn_name.as_str(), "rememberMcpApp" | "useMcpApp") {
                return true;
            }
            if fn_name == "DisposableEffect" {
                if let Some(tl) = trailing_lambda {
                    absorb_exo_player_effect_stmts(&tl.body, ctx);
                }
                return true;
            }
            if fn_name == "LaunchedEffect" {
                if let Some(tl) = trailing_lambda {
                    if absorb_exo_player_only_launched_effect(&tl.body, ctx) {
                        return true;
                    }
                    let mut eff_ctx = ctx.clone();
                    let is_active_bound = hooks.state_keys.contains("isActive")
                        || hooks.var_to_state_ident.contains_key("isActive")
                        || ctx.local_vars.contains("isActive")
                        || ctx.top_level_derived_vars.contains("isActive")
                        || ctx.aliases.contains_key("isActive")
                        || ctx.expr_aliases.contains_key("isActive");
                    if !is_active_bound {
                        eff_ctx.aliases.insert("isActive".to_string(), "true".to_string());
                        eff_ctx.expr_aliases.insert(
                            "isActive".to_string(),
                            Expr::BoolLit(true, crate::diag::Span::default()),
                        );
                    }
                    if let Some(timer_line) =
                        try_lower_launched_effect_timer(args, &tl.body, ctx, &eff_ctx, hooks)
                    {
                        hooks.hook_lines.push(timer_line);
                        return true;
                    }
                    let stmts =
                        crate::lower::actions::lower_action_stmt_block(&tl.body, &eff_ctx, hooks);
                    if !stmts.is_empty() {
                        let body = stmts.join("; ");
                        let deps = collect_launched_effect_deps(args, ctx);
                        let deps_js = if js_body_requires_script_mount(&body) {
                            String::new()
                        } else {
                            deps.join(", ")
                        };
                        hooks
                            .hook_lines
                            .push(format!("  useEffect(() => {{ {body}; }}, [{deps_js}]);"));
                    }
                    return true;
                }
            }
            if fn_name == "rememberState" && args.len() >= 2 {
                if let Expr::StringLit(key, _) = &args[0].value {
                    let init_js = ctx.lower_expr(&args[1].value);
                    let setter = format!("set{}", capitalize(key));
                    hooks
                        .hook_lines
                        .push(format!("  const [{key}, {setter}] = useState({init_js});"));
                    hooks.state_keys.insert(key.clone());
                    hooks.var_to_state_ident.insert(key.clone(), key.clone());
                    if init_js.starts_with('[') {
                        ctx.list_vars.insert(key.clone());
                    }
                    return true;
                }
            }
        }
    }
    false
}

fn emit_entity_set_hook(
    prop: Option<&PropDecl>,
    args: &[CallArg],
    ctx: &mut ExprLowerContext,
    hooks: &mut ExtractedHooks,
) {
    let id_str = args
        .first()
        .and_then(|a| match &a.value {
            Expr::StringLit(s, _) => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_else(|| "items".to_string());
    let mut opt_parts = Vec::new();
    for (idx, arg) in args.iter().enumerate() {
        if idx == 0 && arg.name.as_deref().unwrap_or("id") == "id" {
            continue;
        }
        if let Some(aname) = &arg.name {
            let aval = ctx.lower_expr(&arg.value);
            opt_parts.push(format!("{aname}: {aval}"));
        } else if idx == 1 {
            let aval = ctx.lower_expr(&arg.value);
            opt_parts.push(format!("fetchUrl: {aval}"));
        }
    }
    let opts_str = format!("{{{}}}", opt_parts.join(", "));
    let Some(prop) = prop else {
        hooks.hook_lines.push(format!("  useEntitySet('{id_str}', {opts_str});"));
        return;
    };
    let first_var =
        prop.destructured_names.first().map(String::as_str).unwrap_or(prop.name.as_str());
    if first_var == "_" || first_var.is_empty() {
        hooks.hook_lines.push(format!("  useEntitySet('{id_str}', {opts_str});"));
    } else {
        ctx.local_vars.insert(first_var.to_string());
        // A named status (`val (ids, meta) = rememberEntitySet(...)`): `meta.loading`,
        // `meta.error` and `meta.refetch()` read the status bindings.
        if let Some(meta) =
            prop.destructured_names.get(1).filter(|m| !m.is_empty() && m.as_str() != "_")
        {
            for member in ["loading", "error", "refetch"] {
                ctx.aliases.insert(format!("{meta}.{member}"), member.to_string());
            }
        }
        hooks.hook_lines.push(format!(
            "  const [{first_var}, {{loading, error, refetch}}] = useEntitySet('{id_str}', {opts_str});"
        ));
    }
}

fn extract_keyed_state_args(
    fallback_name: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
) -> (String, String) {
    if args.len() >= 2 {
        if let Expr::StringLit(k, _) = &args[0].value {
            let init_js = ctx.lower_expr(&args[1].value);
            return (k.clone(), init_js);
        }
    }
    if args.len() == 1 {
        let init_js = ctx.lower_expr(&args[0].value);
        return (fallback_name.to_string(), init_js);
    }
    (fallback_name.to_string(), "null".to_string())
}

/// The value of a `remember { block }` / `derivedStateOf { block }` body. A block with a loop
/// runs as written (an immediately invoked function): folding a loop that reads state into one
/// expression unrolls it, and an accumulator updated per iteration (`if (v > maxVal) maxVal =
/// v`) doubles the expression each time. Loop-free blocks fold to one expression.
fn lower_remember_block_js(body: &[Stmt], ctx: &ExprLowerContext) -> String {
    fn has_loop(stmts: &[Stmt]) -> bool {
        stmts.iter().any(|s| match s {
            Stmt::For { .. } | Stmt::While { .. } => true,
            Stmt::If { then_branch, else_branch, .. } => {
                has_loop(then_branch) || has_loop(else_branch)
            }
            Stmt::When { branches, .. } => branches.iter().any(|b| has_loop(&b.body)),
            _ => false,
        })
    }
    if !has_loop(body) {
        return crate::expr::comprehensions::lower_lambda_expr_body(body, ctx);
    }
    let mut sub_ctx = ctx.clone();
    let mut sb_vars = std::collections::BTreeSet::new();
    let stmts = crate::lower::lower_js_helper_stmts(body, &mut sub_ctx, &mut sb_vars, None, true);
    format!("(() => {{ {} }})()", stmts.join(" "))
}

fn inspect_remember_lambda_expr(
    expr: &Expr,
    ctx: &ExprLowerContext,
) -> Option<(bool, bool, String)> {
    if let Expr::Call { callee, args, trailing_lambda, .. } = expr {
        if let Expr::Ident(fn_name, _) = callee.as_ref() {
            match fn_name.as_str() {
                "Regex" => {
                    if let Some(first) = args.first() {
                        if let Expr::StringLit(pat, _) = &first.value {
                            return Some((true, false, pat.clone()));
                        }
                    }
                }
                "mutableStateOf"
                | "mutableIntStateOf"
                | "mutableLongStateOf"
                | "mutableFloatStateOf"
                | "mutableDoubleStateOf" => {
                    let is_int =
                        matches!(fn_name.as_str(), "mutableIntStateOf" | "mutableLongStateOf")
                            || (fn_name == "mutableStateOf"
                                && args.first().is_some_and(|a| ctx.is_int_expr(&a.value)));
                    let init_js = args
                        .first()
                        .map(|a| {
                            if let Expr::Ident(id_name, _) = &a.value {
                                if let Some(inlined) = ctx.derived_js_inits.get(id_name) {
                                    return inlined.clone();
                                }
                            }
                            ctx.lower_expr(&a.value)
                        })
                        .unwrap_or_else(|| "null".to_string());
                    return Some((false, is_int, init_js));
                }
                "mutableStateListOf" => {
                    if args.len() == 1 && ctx.is_list_expr(&args[0].value) {
                        return Some((false, false, ctx.lower_expr(&args[0].value)));
                    }
                    let items: Vec<String> =
                        args.iter().map(|a| ctx.lower_expr(&a.value)).collect();
                    return Some((false, false, format!("[{}]", items.join(", "))));
                }
                _ => {}
            }
        }
        if let Expr::Member { target, name, .. } = callee.as_ref() {
            if name == "apply" {
                if let Expr::Call { callee: inner_callee, args: inner_args, .. } = target.as_ref() {
                    if matches!(inner_callee.as_ref(), Expr::Ident(n, _) if n == "mutableStateListOf")
                    {
                        if let Some(tl) = trailing_lambda {
                            for s in &tl.body {
                                if let Stmt::Expr(Expr::Call {
                                    callee: sc,
                                    args: sa,
                                    trailing_lambda: Some(stl),
                                    ..
                                }) = s
                                {
                                    if matches!(sc.as_ref(), Expr::Ident(rn, _) if rn == "repeat") {
                                        if let (
                                            Some(n_arg),
                                            Some(Stmt::Expr(Expr::Call {
                                                callee: ac,
                                                args: aa,
                                                ..
                                            })),
                                        ) = (sa.first(), stl.body.last())
                                        {
                                            if matches!(ac.as_ref(), Expr::Ident(an, _) if an == "add")
                                            {
                                                if let Some(v_arg) = aa.first() {
                                                    let v_js = ctx.lower_expr(&v_arg.value);
                                                    if let Some(n) =
                                                        crate::expr::const_fold::eval_const_int_with_ctx(
                                                            &n_arg.value,
                                                            ctx,
                                                        )
                                                    {
                                                        if (0..=256).contains(&n) {
                                                            let items = vec![v_js; n as usize];
                                                            return Some((
                                                                false,
                                                                false,
                                                                format!("[{}]", items.join(", ")),
                                                            ));
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                if let Stmt::For { vars, iterable, body, .. } = s {
                                    if vars.len() == 1 {
                                        if let Some(Stmt::Expr(Expr::Call {
                                            callee: ac,
                                            args: aa,
                                            ..
                                        })) = body.last()
                                        {
                                            if matches!(ac.as_ref(), Expr::Ident(an, _) if an == "add")
                                            {
                                                if let (Some(v_arg), Some(nums)) = (
                                                    aa.first(),
                                                    crate::expr::const_fold::eval_static_int_range_with_ctx(
                                                        iterable, ctx,
                                                    ),
                                                ) {
                                                    if nums.len() <= 256 {
                                                        let var_name = &vars[0];
                                                        let items: Vec<String> = nums
                                                            .into_iter()
                                                            .map(|n| {
                                                                let mut sub_ctx = ctx.clone();
                                                                sub_ctx.local_vars.remove(var_name);
                                                                sub_ctx.aliases.insert(
                                                                    var_name.clone(),
                                                                    n.to_string(),
                                                                );
                                                                sub_ctx.expr_aliases.insert(
                                                                    var_name.clone(),
                                                                    Expr::IntLit(
                                                                        n,
                                                                        v_arg.value.span(),
                                                                    ),
                                                                );
                                                                sub_ctx.int_vars.insert(
                                                                    var_name.clone(),
                                                                );
                                                                sub_ctx.lower_expr(&v_arg.value)
                                                            })
                                                            .collect();
                                                        return Some((
                                                            false,
                                                            false,
                                                            format!("[{}]", items.join(", ")),
                                                        ));
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        let items: Vec<String> =
                            inner_args.iter().map(|a| ctx.lower_expr(&a.value)).collect();
                        return Some((false, false, format!("[{}]", items.join(", "))));
                    }
                }
            }
        }
    }
    None
}

fn is_mutable_collection_init(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Call { callee, .. }
            if matches!(
                callee.as_ref(),
                Expr::Ident(n, _)
                    if matches!(
                        n.as_str(),
                        "mutableListOf"
                            | "arrayListOf"
                            | "ArrayDeque"
                            | "mutableSetOf"
                            | "hashSetOf"
                            | "linkedSetOf"
                            | "HashSet"
                            | "LinkedHashSet"
                            | "mutableMapOf"
                            | "hashMapOf"
                            | "linkedMapOf"
                            | "HashMap"
                            | "LinkedHashMap"
                            | "IntArray"
                            | "LongArray"
                            | "FloatArray"
                            | "DoubleArray"
                            | "BooleanArray"
                    )
            )
    )
}

fn stmts_mutate_composable_local(stmts: &[Stmt], var_name: &str) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Assign { target, .. } => match target {
            Expr::Ident(v, _) => v == var_name,
            Expr::Index { target: coll, .. } => {
                matches!(coll.as_ref(), Expr::Ident(v, _) if v == var_name)
            }
            _ => false,
        },
        Stmt::Expr(Expr::Call { callee, .. }) => {
            if let Expr::Member { target, name, .. } = callee.as_ref() {
                if matches!(
                    name.as_str(),
                    "add"
                        | "addLast"
                        | "addFirst"
                        | "addAll"
                        | "removeFirst"
                        | "removeFirstOrNull"
                        | "removeLast"
                        | "removeLastOrNull"
                        | "removeAt"
                        | "clear"
                        | "put"
                        | "set"
                        | "remove"
                ) {
                    return matches!(target.as_ref(), Expr::Ident(v, _) if v == var_name);
                }
            }
            false
        }
        Stmt::If { then_branch, else_branch, .. } => {
            stmts_mutate_composable_local(then_branch, var_name)
                || stmts_mutate_composable_local(else_branch, var_name)
        }
        Stmt::For { body, .. } => stmts_mutate_composable_local(body, var_name),
        _ => false,
    })
}

struct DelayStep {
    ms_js: String,
    frame_stmts: Vec<Stmt>,
    frame_param: Option<(String, String)>,
}

fn extract_frame_lambda_from_call<'a>(
    args: &'a [CallArg],
    trailing_lambda: Option<&'a crate::ast::LambdaExpr>,
) -> Option<Option<&'a crate::ast::LambdaExpr>> {
    if let Some(tl) = trailing_lambda {
        if args.is_empty() {
            return Some(Some(tl));
        }
        return None;
    }
    if args.is_empty() {
        return Some(None);
    }
    if args.len() == 1 {
        if let Expr::Lambda(l) = &args[0].value {
            return Some(Some(l));
        }
    }
    None
}

fn extract_delay_step(stmt: &Stmt, ctx: &ExprLowerContext) -> Option<DelayStep> {
    match stmt {
        Stmt::Expr(Expr::Call { callee, args, trailing_lambda, .. }) => {
            let callee_name = match callee.as_ref() {
                Expr::Ident(n, _) => Some(n.as_str()),
                Expr::Member { name, .. } => Some(name.as_str()),
                _ => None,
            }?;
            if callee_name == "delay" && args.len() == 1 && trailing_lambda.is_none() {
                return Some(DelayStep {
                    ms_js: ctx.lower_expr(&args[0].value),
                    frame_stmts: Vec::new(),
                    frame_param: None,
                });
            }
            if matches!(callee_name, "withFrameMillis" | "withFrameNanos") {
                let opt_l = extract_frame_lambda_from_call(args, trailing_lambda.as_deref())?;
                let now_js = if callee_name == "withFrameNanos" {
                    "(Date.now() * 1000000)".to_string()
                } else {
                    "Date.now()".to_string()
                };
                if let Some(tl) = opt_l {
                    let param_name = match tl.params.first() {
                        Some(crate::ast::LambdaParam::Single(p)) => p.clone(),
                        _ => "it".to_string(),
                    };
                    return Some(DelayStep {
                        ms_js: "16".to_string(),
                        frame_stmts: tl.body.clone(),
                        frame_param: Some((param_name, now_js)),
                    });
                }
                return Some(DelayStep {
                    ms_js: "16".to_string(),
                    frame_stmts: Vec::new(),
                    frame_param: None,
                });
            }
            None
        }
        Stmt::Prop(prop) => {
            let Some(Expr::Call { callee, args, trailing_lambda, .. }) = &prop.init else {
                return None;
            };
            let callee_name = match callee.as_ref() {
                Expr::Ident(n, _) => Some(n.as_str()),
                Expr::Member { name, .. } => Some(name.as_str()),
                _ => None,
            }?;
            if !matches!(callee_name, "withFrameMillis" | "withFrameNanos") {
                return None;
            }
            let opt_l = extract_frame_lambda_from_call(args, trailing_lambda.as_deref())?;
            let now_js = if callee_name == "withFrameNanos" {
                "(Date.now() * 1000000)".to_string()
            } else {
                "Date.now()".to_string()
            };
            let mut frame_stmts = Vec::new();
            let mut frame_param = None;
            if let Some(tl) = opt_l {
                let param_name = match tl.params.first() {
                    Some(crate::ast::LambdaParam::Single(p)) => p.clone(),
                    _ => "it".to_string(),
                };
                frame_param = Some((param_name.clone(), now_js.clone()));
                if let Some((last, prefix)) = tl.body.split_last() {
                    frame_stmts.extend_from_slice(prefix);
                    let ret_expr = match last {
                        Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => e.clone(),
                        other => {
                            frame_stmts.push(other.clone());
                            Expr::Ident(param_name, prop.span)
                        }
                    };
                    let mut p = prop.clone();
                    p.init = Some(ret_expr);
                    frame_stmts.push(Stmt::Prop(p));
                } else {
                    let mut p = prop.clone();
                    p.init = Some(Expr::Ident(param_name, prop.span));
                    frame_stmts.push(Stmt::Prop(p));
                }
            }
            Some(DelayStep { ms_js: "16".to_string(), frame_stmts, frame_param })
        }
        _ => None,
    }
}

fn lower_step_and_rest_stmts(
    step: &DelayStep,
    rest: &[Stmt],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> Vec<String> {
    let mut step_ctx = ctx.clone();
    if let Some((ref p_name, ref ts_js)) = step.frame_param {
        step_ctx.local_vars.remove(p_name);
        step_ctx.aliases.insert(p_name.clone(), ts_js.clone());
    }
    let mut combined: Vec<Stmt> = Vec::with_capacity(step.frame_stmts.len() + rest.len());
    combined.extend(step.frame_stmts.iter().cloned());
    combined.extend(rest.iter().cloned());
    crate::lower::actions::lower_action_stmt_block(&combined, &step_ctx, hooks)
}

fn extract_while_delay_stmts(
    w_body: &[Stmt],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> Option<(String, Vec<String>)> {
    if let Some(first) = w_body.first() {
        if let Some(step) = extract_delay_step(first, ctx) {
            if !stmts_contain_any_delay_call(&w_body[1..], ctx) {
                return Some((
                    step.ms_js.clone(),
                    lower_step_and_rest_stmts(&step, &w_body[1..], ctx, hooks),
                ));
            }
        }
    }
    if let Some(last) = w_body.last() {
        if let Some(step) = extract_delay_step(last, ctx) {
            let prefix = &w_body[..w_body.len() - 1];
            if !stmts_contain_any_delay_call(prefix, ctx) {
                let mut tick = crate::lower::actions::lower_action_stmt_block(prefix, ctx, hooks);
                tick.extend(lower_step_and_rest_stmts(&step, &[], ctx, hooks));
                return Some((step.ms_js, tick));
            }
        }
    }
    None
}

fn stmts_contain_any_delay_call(stmts: &[Stmt], ctx: &ExprLowerContext) -> bool {
    stmts.iter().any(|s| {
        if extract_delay_step(s, ctx).is_some() {
            return true;
        }
        match s {
            Stmt::If { then_branch, else_branch, .. } => {
                stmts_contain_any_delay_call(then_branch, ctx)
                    || stmts_contain_any_delay_call(else_branch, ctx)
            }
            Stmt::When { branches, .. } => {
                branches.iter().any(|b| stmts_contain_any_delay_call(&b.body, ctx))
            }
            Stmt::While { body, .. } | Stmt::For { body, .. } => {
                stmts_contain_any_delay_call(body, ctx)
            }
            Stmt::Expr(Expr::TryExpr { try_body, catch_body, .. }) => {
                stmts_contain_any_delay_call(try_body, ctx)
                    || stmts_contain_any_delay_call(catch_body, ctx)
            }
            _ => false,
        }
    })
}

fn collect_launched_effect_deps(args: &[CallArg], ctx: &ExprLowerContext) -> Vec<String> {
    args.iter()
        .filter_map(|a| match &a.value {
            Expr::Ident(n, _) if n == "Unit" => None,
            Expr::BoolLit(_, _)
            | Expr::IntLit(_, _)
            | Expr::FloatLit(_, _)
            | Expr::StringLit(_, _)
            | Expr::NullLit(_) => None,
            other => Some(ctx.lower_expr(other)),
        })
        .collect()
}

fn js_body_requires_script_mount(js: &str) -> bool {
    js.contains("Date.now()")
        || js.contains("for (")
        || js.contains("while (")
        || js.contains("const ")
        || js.contains("let ")
        || js.contains("function ")
}

fn try_lower_sequential_timeouts(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    is_root: bool,
    uses_script_mount: &mut bool,
) -> Option<String> {
    let first = stmts.first()?;
    let step = extract_delay_step(first, ctx)?;
    let rest = &stmts[1..];
    // Split `rest` at the next top-level delay step (if any)
    let next_delay_idx = rest.iter().position(|s| extract_delay_step(s, ctx).is_some());
    if let Some(split_at) = next_delay_idx {
        let segment = &rest[..split_at];
        if stmts_contain_any_delay_call(segment, ctx)
            || segment.iter().any(|s| matches!(s, Stmt::While { .. }))
        {
            return None;
        }
        let seg_stmts = lower_step_and_rest_stmts(&step, segment, ctx, hooks);
        let nested =
            try_lower_sequential_timeouts(&rest[split_at..], ctx, hooks, false, uses_script_mount)?;
        let seg_js = if seg_stmts.is_empty() {
            nested
        } else {
            format!("{}; {nested}", seg_stmts.join("; "))
        };
        if js_body_requires_script_mount(&seg_js) {
            *uses_script_mount = true;
        }
        if is_root {
            Some(format!(
                "const __timer = setTimeout(() => {{ {seg_js} }}, {}); return () => clearTimeout(__timer);",
                step.ms_js
            ))
        } else {
            Some(format!("setTimeout(() => {{ {seg_js} }}, {});", step.ms_js))
        }
    } else {
        // Check if `rest` is a single timer `while` loop (`delay(initMs); while (...) { delay(ms);
        // ... }`)
        if let [Stmt::While { cond: w_cond, body: w_body, .. }] = rest {
            let (loop_ms, tick_stmts) = extract_while_delay_stmts(w_body, ctx, hooks)?;
            if tick_stmts.is_empty() {
                return None;
            }
            *uses_script_mount = true;
            let pre_stmts = lower_step_and_rest_stmts(&step, &[], ctx, hooks);
            let pre_js = if pre_stmts.is_empty() {
                String::new()
            } else {
                format!("{}; ", pre_stmts.join("; "))
            };
            let tick_js = tick_stmts.join("; ");
            let inner = if matches!(ctx.resolve_expr(w_cond), Expr::BoolLit(true, _)) {
                format!("{tick_js};")
            } else {
                let wc = ctx.lower_expr(w_cond);
                format!("if ({wc}) {{ {tick_js}; }}")
            };
            return Some(format!(
                "let __iv: any = null; const __timer = setTimeout(() => {{ {pre_js}__iv = setInterval(() => {{ {inner} }}, {loop_ms}); }}, {}); return () => {{ clearTimeout(__timer); if (__iv !== null) clearInterval(__iv); }};",
                step.ms_js
            ));
        }
        if stmts_contain_any_delay_call(rest, ctx)
            || rest.iter().any(|s| matches!(s, Stmt::While { .. }))
        {
            return None;
        }
        let after_stmts = lower_step_and_rest_stmts(&step, rest, ctx, hooks);
        if after_stmts.is_empty() {
            return None;
        }
        let after_js = after_stmts.join("; ");
        if js_body_requires_script_mount(&after_js) {
            *uses_script_mount = true;
        }
        if is_root {
            Some(format!(
                "const __timer = setTimeout(() => {{ {after_js}; }}, {}); return () => clearTimeout(__timer);",
                step.ms_js
            ))
        } else {
            Some(format!("setTimeout(() => {{ {after_js}; }}, {});", step.ms_js))
        }
    }
}

fn try_lower_launched_effect_timer(
    args: &[CallArg],
    body: &[Stmt],
    outer_ctx: &ExprLowerContext,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> Option<String> {
    let deps = collect_launched_effect_deps(args, outer_ctx);
    let deps_js = deps.join(", ");

    // Case 0: One-shot or chained delayed effect `delay(ms); stmts...`
    if body.first().is_some_and(|f| extract_delay_step(f, ctx).is_some()) {
        let mut uses_script_mount = false;
        let timeout_body =
            try_lower_sequential_timeouts(body, ctx, hooks, true, &mut uses_script_mount)?;
        let eff_deps = if uses_script_mount { "" } else { deps_js.as_str() };
        return Some(format!("  useEffect(() => {{ {timeout_body} }}, [{eff_deps}]);"));
    }

    // Case 1: `if (cond) { delay(ms); tick... } [else ...]`
    if let [Stmt::If { cond, then_branch, else_branch, .. }] = body {
        if let Some(first) = then_branch.first() {
            if let Some(step) = extract_delay_step(first, ctx) {
                if !stmts_contain_any_delay_call(&then_branch[1..], ctx)
                    && !stmts_contain_any_delay_call(else_branch, ctx)
                {
                    let tick_stmts =
                        lower_step_and_rest_stmts(&step, &then_branch[1..], ctx, hooks);
                    if tick_stmts.is_empty() {
                        return None;
                    }
                    let cond_js = ctx.lower_expr(cond);
                    let tick_js = tick_stmts.join("; ");
                    let else_stmts =
                        crate::lower::actions::lower_action_stmt_block(else_branch, ctx, hooks);
                    let eff_deps =
                        if js_body_requires_script_mount(&tick_js) { "" } else { deps_js.as_str() };
                    if else_stmts.is_empty() {
                        if eff_deps.is_empty() && !deps.is_empty() {
                            return Some(format!(
                                "  useEffect(() => {{ const __timer = setInterval(() => {{ if ({cond_js}) {{ {tick_js}; }} }}, {}); return () => clearInterval(__timer); }}, []);",
                                step.ms_js
                            ));
                        }
                        return Some(format!(
                            "  useEffect(() => {{ if ({cond_js}) {{ const __timer = setInterval(() => {{ {tick_js}; }}, {}); return () => clearInterval(__timer); }} }}, [{eff_deps}]);",
                            step.ms_js
                        ));
                    } else {
                        let else_js = else_stmts.join("; ");
                        return Some(format!(
                            "  useEffect(() => {{ if ({cond_js}) {{ const __timer = setInterval(() => {{ {tick_js}; }}, {}); return () => clearInterval(__timer); }} else {{ {else_js}; }} }}, [{eff_deps}]);",
                            step.ms_js
                        ));
                    }
                }
            }
        }
        // Case 3: `if (outer_cond) { while (w_cond) { delay(ms); tick... }; after... } [else ...]`
        if let Some(Stmt::While { cond: w_cond, body: w_body, .. }) = then_branch.first() {
            if let Some((ms_js, tick_stmts)) = extract_while_delay_stmts(w_body, ctx, hooks) {
                if tick_stmts.is_empty() {
                    return None;
                }
                let outer_cond_js = ctx.lower_expr(cond);
                let tick_js = tick_stmts.join("; ");
                let after_stmts =
                    crate::lower::actions::lower_action_stmt_block(&then_branch[1..], ctx, hooks);
                let inner_body = if matches!(ctx.resolve_expr(w_cond), Expr::BoolLit(true, _)) {
                    format!("{tick_js};")
                } else {
                    let w_cond_js = ctx.lower_expr(w_cond);
                    if after_stmts.is_empty() {
                        format!("if ({w_cond_js}) {{ {tick_js}; }}")
                    } else {
                        let after_js = after_stmts.join("; ");
                        format!("if ({w_cond_js}) {{ {tick_js}; }} else {{ {after_js}; }}")
                    }
                };
                let eff_deps =
                    if js_body_requires_script_mount(&inner_body) { "" } else { deps_js.as_str() };
                let else_stmts =
                    crate::lower::actions::lower_action_stmt_block(else_branch, ctx, hooks);
                if else_stmts.is_empty() {
                    if eff_deps.is_empty() && !deps.is_empty() {
                        return Some(format!(
                            "  useEffect(() => {{ const __timer = setInterval(() => {{ if ({outer_cond_js}) {{ {inner_body} }} }}, {ms_js}); return () => clearInterval(__timer); }}, []);"
                        ));
                    }
                    return Some(format!(
                        "  useEffect(() => {{ if ({outer_cond_js}) {{ const __timer = setInterval(() => {{ {inner_body} }}, {ms_js}); return () => clearInterval(__timer); }} }}, [{eff_deps}]);"
                    ));
                } else {
                    let else_js = else_stmts.join("; ");
                    return Some(format!(
                        "  useEffect(() => {{ if ({outer_cond_js}) {{ const __timer = setInterval(() => {{ {inner_body} }}, {ms_js}); return () => clearInterval(__timer); }} else {{ {else_js}; }} }}, [{eff_deps}]);"
                    ));
                }
            }
        }
    }

    // Case 2: `while (w_cond) { delay(ms); tick... }; [after...]`
    if let Some(Stmt::While { cond: w_cond, body: w_body, .. }) = body.first() {
        let extracted = extract_while_delay_stmts(w_body, ctx, hooks).or_else(|| {
            if let [Stmt::If { cond: if_cond, then_branch, .. }] = w_body.as_slice() {
                let (ms_js, then_stmts) = extract_while_delay_stmts(then_branch, ctx, hooks)?;
                if then_stmts.is_empty() {
                    return None;
                }
                let if_cond_js = ctx.lower_expr(if_cond);
                let then_js = then_stmts.join("; ");
                Some((ms_js, vec![format!("if ({if_cond_js}) {{ {then_js}; }}")]))
            } else {
                None
            }
        });
        if let Some((ms_js, tick_stmts)) = extracted {
            if tick_stmts.is_empty() {
                return None;
            }
            let tick_js = tick_stmts.join("; ");
            let after_stmts =
                crate::lower::actions::lower_action_stmt_block(&body[1..], ctx, hooks);
            let script_mount = js_body_requires_script_mount(&tick_js);
            if matches!(ctx.resolve_expr(w_cond), Expr::BoolLit(true, _)) {
                let eff_deps = if script_mount { "" } else { deps_js.as_str() };
                return Some(format!(
                    "  useEffect(() => {{ const __timer = setInterval(() => {{ {tick_js}; }}, {ms_js}); return () => clearInterval(__timer); }}, [{eff_deps}]);"
                ));
            }
            let w_cond_js = ctx.lower_expr(w_cond);
            let inner_body = if after_stmts.is_empty() {
                format!("if ({w_cond_js}) {{ {tick_js}; }}")
            } else {
                let after_js = after_stmts.join("; ");
                format!("if ({w_cond_js}) {{ {tick_js}; }} else {{ {after_js}; }}")
            };
            if deps.is_empty() || script_mount {
                return Some(format!(
                    "  useEffect(() => {{ const __timer = setInterval(() => {{ {inner_body} }}, {ms_js}); return () => clearInterval(__timer); }}, []);"
                ));
            } else if after_stmts.is_empty() {
                return Some(format!(
                    "  useEffect(() => {{ if ({w_cond_js}) {{ const __timer = setInterval(() => {{ {inner_body} }}, {ms_js}); return () => clearInterval(__timer); }} }}, [{deps_js}]);"
                ));
            } else {
                let after_js = after_stmts.join("; ");
                return Some(format!(
                    "  useEffect(() => {{ if ({w_cond_js}) {{ const __timer = setInterval(() => {{ {inner_body} }}, {ms_js}); return () => clearInterval(__timer); }} else {{ {after_js}; }} }}, [{deps_js}]);"
                ));
            }
        }
    }

    None
}

pub fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn emit_tool_hook(
    args: &[CallArg],
    trailing_lambda: Option<&crate::ast::LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &mut ExtractedHooks,
) {
    let mut name_js = "''".to_string();
    let mut opt_parts = Vec::new();
    let mut has_execute = false;

    for (idx, arg) in args.iter().enumerate() {
        let key = arg.name.as_deref().unwrap_or(match idx {
            0 => "name",
            1 => "description",
            2 => "parameters",
            _ => "",
        });
        match key {
            "name" => {
                name_js = ctx.lower_expr(&arg.value);
            }
            "params" | "parameters" => {
                let params_js = lower_tool_params_map_expr(&arg.value, ctx, hooks);
                opt_parts.push(format!("parameters: {params_js}"));
            }
            "scope" => {
                let scope_js = crate::lower::modifiers::extract_string_or_enum_lower(&arg.value)
                    .map(|s| crate::expr::quote_js_string(&s))
                    .unwrap_or_else(|| ctx.lower_expr(&arg.value));
                opt_parts.push(format!("scope: {scope_js}"));
            }
            "exposedTo" => {
                let exp_js = lower_array_or_expr(&arg.value, ctx);
                opt_parts.push(format!("exposedTo: {exp_js}"));
            }
            "execute" => {
                has_execute = true;
                let h =
                    crate::lower::actions::lower_action_handler(&arg.value, "execute", ctx, hooks);
                opt_parts.push(format!("execute: {h}"));
            }
            "" => {}
            other => {
                let val_js = ctx.lower_expr(&arg.value);
                opt_parts.push(format!("{other}: {val_js}"));
            }
        }
    }

    if !has_execute {
        if let Some(tl) = trailing_lambda {
            let lam_expr = Expr::Lambda(tl.clone());
            let h = crate::lower::actions::lower_action_handler(&lam_expr, "execute", ctx, hooks);
            opt_parts.push(format!("execute: {h}"));
        }
    }

    hooks.hook_lines.push(format!("  useTool({name_js}, {{ {} }});", opt_parts.join(", ")));
}

fn lower_tool_params_map_expr(
    expr: &Expr,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> String {
    if let Expr::Call { callee, args, .. } = expr {
        if let Expr::Ident(fn_name, _) = callee.as_ref() {
            if matches!(fn_name.as_str(), "emptyMap") {
                return "{}".to_string();
            }
            if matches!(fn_name.as_str(), "mapOf" | "mutableMapOf" | "linkedMapOf" | "hashMapOf") {
                let mut entries = Vec::new();
                for arg in args {
                    if let Expr::Binary { op: crate::ast::BinOp::To, left, right, .. } = &arg.value
                    {
                        let pname = match left.as_ref() {
                            Expr::StringLit(s, _) => {
                                if is_simple_js_ident(s) {
                                    s.clone()
                                } else {
                                    crate::expr::quote_js_string(s)
                                }
                            }
                            other => ctx.lower_expr(other),
                        };
                        let pschema = lower_single_tool_param_expr(right, ctx, hooks);
                        entries.push(format!("{pname}: {pschema}"));
                    }
                }
                return format!("{{ {} }}", entries.join(", "));
            }
        }
    }
    ctx.lower_expr(expr)
}

fn lower_single_tool_param_expr(
    expr: &Expr,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> String {
    if let Expr::Call { callee, args, .. } = expr {
        if let Expr::Ident(fn_name, _) = callee.as_ref() {
            if fn_name == "ToolParam" {
                let mut fields = Vec::new();
                for (idx, arg) in args.iter().enumerate() {
                    let key = arg.name.as_deref().unwrap_or(match idx {
                        0 => "type",
                        1 => "description",
                        2 => "required",
                        3 => "bind",
                        _ => "",
                    });
                    match key {
                        "" => {}
                        "enumValues" | "enum" => {
                            let arr_js = lower_array_or_expr(&arg.value, ctx);
                            fields.push(format!("enum: {arr_js}"));
                        }
                        "bind" => {
                            let bind_js = lower_tool_param_bind_expr(&arg.value, ctx, hooks);
                            fields.push(format!("bind: {bind_js}"));
                        }
                        "properties" => {
                            let props_js = lower_tool_params_map_expr(&arg.value, ctx, hooks);
                            fields.push(format!("properties: {props_js}"));
                        }
                        other => {
                            fields.push(format!("{other}: {}", ctx.lower_expr(&arg.value)));
                        }
                    }
                }
                return format!("{{ {} }}", fields.join(", "));
            }
            if matches!(fn_name.as_str(), "mapOf" | "mutableMapOf" | "linkedMapOf" | "hashMapOf") {
                let mut fields = Vec::new();
                for arg in args {
                    if let Expr::Binary { op: crate::ast::BinOp::To, left, right, .. } = &arg.value
                    {
                        let key = match left.as_ref() {
                            Expr::StringLit(s, _) => s.clone(),
                            other => ctx.lower_expr(other),
                        };
                        match key.as_str() {
                            "enumValues" | "enum" => {
                                fields.push(format!("enum: {}", lower_array_or_expr(right, ctx)));
                            }
                            "bind" => {
                                fields.push(format!(
                                    "bind: {}",
                                    lower_tool_param_bind_expr(right, ctx, hooks)
                                ));
                            }
                            "properties" => {
                                fields.push(format!(
                                    "properties: {}",
                                    lower_tool_params_map_expr(right, ctx, hooks)
                                ));
                            }
                            other => {
                                fields.push(format!("{other}: {}", ctx.lower_expr(right)));
                            }
                        }
                    }
                }
                return format!("{{ {} }}", fields.join(", "));
            }
        }
    }
    ctx.lower_expr(expr)
}

fn lower_tool_param_bind_expr(
    expr: &Expr,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> String {
    match expr {
        Expr::Ident(id, _) => hooks.resolve_state_ident(id).to_string(),
        Expr::StringLit(s, _) => {
            let ident = hooks.resolve_state_ident(s);
            if hooks.state_keys.contains(ident) || is_simple_js_ident(ident) {
                ident.to_string()
            } else {
                crate::expr::quote_js_string(s)
            }
        }
        other => ctx.lower_expr(other),
    }
}

fn lower_array_or_expr(expr: &Expr, ctx: &ExprLowerContext) -> String {
    if let Expr::Call { callee, args, .. } = expr {
        if let Expr::Ident(fn_name, _) = callee.as_ref() {
            if matches!(fn_name.as_str(), "listOf" | "arrayOf" | "mutableListOf" | "setOf") {
                let items: Vec<String> = args.iter().map(|a| ctx.lower_expr(&a.value)).collect();
                return format!("[{}]", items.join(", "));
            }
        }
    }
    ctx.lower_expr(expr)
}

fn is_simple_js_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_' || first == '$')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

fn is_pure_ast_alias_init(expr: &Expr, hooks: &ExtractedHooks) -> bool {
    let Expr::Call { callee, .. } = expr else {
        return false;
    };
    match callee.as_ref() {
        Expr::Ident(n, _) => matches!(
            n.as_str(),
            "buildAnnotatedString"
                | "TextStyle"
                | "SpanStyle"
                | "TextLinkStyles"
                | "LinkInteractionListener"
        ),
        Expr::Member { target, name, .. } => {
            if matches!(target.as_ref(), Expr::Ident(tn, _) if tn == "LinkAnnotation")
                && matches!(name.as_str(), "Url" | "Clickable")
            {
                return true;
            }
            if name == "measure" {
                if let Expr::Ident(recv, _) = target.as_ref() {
                    if hooks.handle_vars.get(recv).is_some_and(|(k, _)| k == "text_measurer") {
                        return true;
                    }
                }
            }
            false
        }
        _ => false,
    }
}

fn format_clean_anim_float(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.4}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn parse_infinite_anim_spec(
    method_name: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
) -> Option<crate::expr::InfiniteAnimSpec> {
    let init_expr = crate::lower::styles::find_arg(args, "initialValue", Some(0))?;
    let target_expr = crate::lower::styles::find_arg(args, "targetValue", Some(1))?;
    let spec_expr = crate::lower::styles::find_arg(args, "animationSpec", Some(2));

    let is_color = method_name == "animateColor"
        || crate::lower::styles::try_lower_color_expr(ctx.resolve_expr(init_expr)).is_some();

    let fmt_endpoint = |e: &Expr| -> String {
        let res = ctx.resolve_expr(e);
        if is_color {
            if let Some(c) = crate::lower::styles::try_lower_color_expr(res) {
                return c;
            }
            return crate::lower::styles::lower_color_style_val(res, ctx)
                .trim_matches('\'')
                .trim_matches('"')
                .to_string();
        }
        if let Some(fv) = crate::expr::const_fold::eval_const_float_with_ctx(res, ctx) {
            return format_clean_anim_float(fv);
        }
        ctx.lower_expr(res)
    };

    let initial_value = fmt_endpoint(init_expr);
    let target_value = fmt_endpoint(target_expr);

    let mut duration_ms = 1000_u64;
    let mut delay_ms = 0_u64;
    let mut reverse = false;

    if let Some(se) = spec_expr {
        let se_res = ctx.resolve_expr(se);
        if let Expr::Call { callee, args: s_args, .. } = se_res {
            let s_name = match callee.as_ref() {
                Expr::Ident(n, _) | Expr::Member { name: n, .. } => n.as_str(),
                _ => "",
            };
            if s_name == "infiniteRepeatable" {
                if let Some(anim_e) = crate::lower::styles::find_arg(s_args, "animation", Some(0)) {
                    extract_tween_or_keyframes_timing(
                        ctx.resolve_expr(anim_e),
                        ctx,
                        &mut duration_ms,
                        &mut delay_ms,
                    );
                }
                if let Some(rm_e) = crate::lower::styles::find_arg(s_args, "repeatMode", Some(1)) {
                    let rm_res = ctx.resolve_expr(rm_e);
                    reverse = match rm_res {
                        Expr::Member { name, .. } => name == "Reverse",
                        Expr::Ident(n, _) => n == "Reverse",
                        _ => false,
                    };
                }
            } else {
                extract_tween_or_keyframes_timing(se_res, ctx, &mut duration_ms, &mut delay_ms);
            }
        }
    }

    Some(crate::expr::InfiniteAnimSpec {
        initial_value,
        target_value,
        duration_ms: duration_ms.max(1),
        delay_ms,
        reverse,
        is_color,
    })
}

fn extract_tween_or_keyframes_timing(
    expr: &Expr,
    ctx: &ExprLowerContext,
    duration_ms: &mut u64,
    delay_ms: &mut u64,
) {
    let Expr::Call { callee, args, trailing_lambda, .. } = expr else {
        return;
    };
    let name = match callee.as_ref() {
        Expr::Ident(n, _) | Expr::Member { name: n, .. } => n.as_str(),
        _ => "",
    };
    match name {
        "tween" => {
            *duration_ms = crate::lower::styles::find_arg(args, "durationMillis", Some(0))
                .and_then(|e| crate::expr::const_fold::eval_const_int_with_ctx(e, ctx))
                .map(|v| v.max(1) as u64)
                .unwrap_or(300);
            *delay_ms = crate::lower::styles::find_arg(args, "delayMillis", Some(1))
                .and_then(|e| crate::expr::const_fold::eval_const_int_with_ctx(e, ctx))
                .map(|v| v.max(0) as u64)
                .unwrap_or(0);
        }
        "keyframes" => {
            if let Some(tl) = trailing_lambda {
                for stmt in &tl.body {
                    if let Stmt::Assign { target: Expr::Ident(k, _), value, .. } = stmt {
                        if k == "durationMillis" {
                            if let Some(iv) =
                                crate::expr::const_fold::eval_const_int_with_ctx(value, ctx)
                            {
                                *duration_ms = iv.max(1) as u64;
                            }
                        } else if k == "delayMillis" {
                            if let Some(iv) =
                                crate::expr::const_fold::eval_const_int_with_ctx(value, ctx)
                            {
                                *delay_ms = iv.max(0) as u64;
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

pub(crate) fn is_exo_player_builder_build(expr: &Expr) -> bool {
    match expr {
        Expr::Call { callee, .. } => match callee.as_ref() {
            Expr::Member { target, name, .. } => {
                if name == "build" {
                    return is_exo_player_builder_chain(target);
                }
                if matches!(name.as_str(), "apply" | "also") {
                    return is_exo_player_builder_build(target);
                }
                false
            }
            _ => false,
        },
        _ => false,
    }
}

fn is_exo_player_builder_chain(expr: &Expr) -> bool {
    match expr {
        Expr::Call { callee, .. } => match callee.as_ref() {
            Expr::Member { target, name, .. } => {
                if name == "Builder" {
                    return matches!(
                        target.as_ref(),
                        Expr::Ident(n, _) if matches!(n.as_str(), "ExoPlayer" | "SimpleExoPlayer")
                    ) || matches!(
                        target.as_ref(),
                        Expr::Member { name: tn, .. }
                            if matches!(tn.as_str(), "ExoPlayer" | "SimpleExoPlayer")
                    );
                }
                is_exo_player_builder_chain(target)
            }
            _ => false,
        },
        _ => false,
    }
}

pub(crate) fn try_parse_exo_player_expr(
    expr: &Expr,
    default_id: &str,
    ctx: &ExprLowerContext,
) -> Option<crate::expr::ExoPlayerSpec> {
    if !is_exo_player_builder_build(expr) {
        return None;
    }
    let mut spec =
        crate::expr::ExoPlayerSpec { target_node_id: default_id.to_string(), ..Default::default() };
    if let Expr::Call { callee, trailing_lambda: Some(tl), .. } = expr {
        if let Expr::Member { name, .. } = callee.as_ref() {
            if matches!(name.as_str(), "apply" | "also") {
                let recv_param = tl.params.first().and_then(|p| match p {
                    crate::ast::LambdaParam::Single(s) => Some(s.as_str()),
                    _ => None,
                });
                let mut local_listeners = std::collections::BTreeMap::new();
                apply_exo_player_config_stmts(
                    &tl.body,
                    recv_param,
                    &mut local_listeners,
                    &mut spec,
                    ctx,
                );
            }
        }
    }
    Some(spec)
}

fn try_parse_exo_player_remember(
    body: &[Stmt],
    prop_name: &str,
    ctx: &ExprLowerContext,
) -> Option<crate::expr::ExoPlayerSpec> {
    let default_id = format!("ae_player_{prop_name}");
    if body.len() == 1 {
        if let Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } = &body[0] {
            return try_parse_exo_player_expr(e, &default_id, ctx);
        }
    }
    let mut player_var: Option<String> = None;
    let mut spec = crate::expr::ExoPlayerSpec { target_node_id: default_id, ..Default::default() };
    let mut local_listeners: std::collections::BTreeMap<String, Expr> =
        std::collections::BTreeMap::new();
    for stmt in body {
        if let Stmt::Prop(p) = stmt {
            if let Some(init) = &p.init {
                if let Some(parsed) =
                    try_parse_exo_player_expr(init, &format!("ae_player_{prop_name}"), ctx)
                {
                    player_var = Some(p.name.clone());
                    spec = parsed;
                    continue;
                }
                if matches!(init, Expr::ObjectLiteral { .. }) {
                    local_listeners.insert(p.name.clone(), init.clone());
                    continue;
                }
            }
        }
        if let Some(pv) = player_var.as_deref() {
            apply_exo_player_config_stmts(
                std::slice::from_ref(stmt),
                Some(pv),
                &mut local_listeners,
                &mut spec,
                ctx,
            );
        }
    }
    player_var.map(|_| spec)
}

fn apply_exo_player_config_stmts(
    stmts: &[Stmt],
    recv_var: Option<&str>,
    local_listeners: &mut std::collections::BTreeMap<String, Expr>,
    spec: &mut crate::expr::ExoPlayerSpec,
    ctx: &ExprLowerContext,
) {
    let matches_recv = |target: &Expr| -> bool {
        match target {
            Expr::This(_) => true,
            Expr::Ident(id, _) => recv_var.is_some_and(|rv| id == rv) || id == "it",
            _ => false,
        }
    };
    for stmt in stmts {
        match stmt {
            Stmt::Prop(p) => {
                if let Some(init @ Expr::ObjectLiteral { .. }) = &p.init {
                    local_listeners.insert(p.name.clone(), init.clone());
                }
            }
            Stmt::Assign { target, value, .. } => {
                let prop_name = match target {
                    Expr::Ident(n, _) if recv_var.is_none() => Some(n.as_str()),
                    Expr::Member { target: t, name, .. } if matches_recv(t) => Some(name.as_str()),
                    _ => None,
                };
                if let Some(pname) = prop_name {
                    match pname {
                        "playWhenReady" => {
                            spec.auto_play = Some(value.clone());
                        }
                        "repeatMode" => {
                            spec.loop_playback = parse_repeat_mode_bool_expr(value, ctx);
                        }
                        "volume" => {
                            spec.muted = parse_volume_muted_expr(value, ctx);
                        }
                        "playbackParameters" => {
                            if let Expr::Call { callee, args, .. } = ctx.resolve_expr(value) {
                                if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "PlaybackParameters")
                                {
                                    if let Some(speed) =
                                        crate::lower::styles::find_arg(args, "speed", Some(0))
                                    {
                                        spec.playback_rate = Some(speed.clone());
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            Stmt::Expr(Expr::Call { callee, args, .. }) => {
                let method_name = match callee.as_ref() {
                    Expr::Ident(n, _) if recv_var.is_none() => Some(n.as_str()),
                    Expr::Member { target: t, name, .. } if matches_recv(t) => Some(name.as_str()),
                    _ => None,
                };
                if let Some(mname) = method_name {
                    match mname {
                        "setMediaItem" | "addMediaItem" => {
                            if let Some(first) = args.first() {
                                parse_exo_media_item_expr(&first.value, spec, ctx);
                            }
                        }
                        "setMediaItems" => {
                            if let Some(first) = args.first() {
                                if let Expr::Call { args: list_args, .. } =
                                    ctx.resolve_expr(&first.value)
                                {
                                    if let Some(item) = list_args.first() {
                                        parse_exo_media_item_expr(&item.value, spec, ctx);
                                    }
                                }
                            }
                        }
                        "setPlaybackSpeed" => {
                            if let Some(first) = args.first() {
                                spec.playback_rate = Some(first.value.clone());
                            }
                        }
                        "play" if args.is_empty() => {
                            spec.auto_play =
                                Some(Expr::BoolLit(true, crate::diag::Span::default()));
                        }
                        "addListener" => {
                            if let Some(first) = args.first() {
                                match &first.value {
                                    Expr::ObjectLiteral { .. } => {
                                        spec.listeners.push(first.value.clone());
                                    }
                                    Expr::Ident(id, _) => {
                                        if let Some(obj) = local_listeners.get(id) {
                                            spec.listeners.push(obj.clone());
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

fn parse_repeat_mode_bool_expr(expr: &Expr, ctx: &ExprLowerContext) -> Option<Expr> {
    let res = ctx.resolve_expr(expr);
    let is_loop_const = |e: &Expr| -> Option<bool> {
        match e {
            Expr::Member { name, .. } | Expr::Ident(name, _) => match name.as_str() {
                "REPEAT_MODE_ONE" | "REPEAT_MODE_ALL" => Some(true),
                "REPEAT_MODE_OFF" => Some(false),
                _ => None,
            },
            Expr::IntLit(0, _) => Some(false),
            Expr::IntLit(1 | 2, _) => Some(true),
            _ => None,
        }
    };
    if let Some(b) = is_loop_const(res) {
        return Some(Expr::BoolLit(b, expr.span()));
    }
    if let Expr::IfExpr { cond, then_branch, else_branch, .. } = res {
        let t_val = then_branch.last().and_then(|s| match s {
            Stmt::Expr(e) => is_loop_const(e),
            _ => None,
        });
        let e_val = else_branch.last().and_then(|s| match s {
            Stmt::Expr(e) => is_loop_const(e),
            _ => None,
        });
        if t_val == Some(true) && e_val == Some(false) {
            return Some((**cond).clone());
        }
    }
    None
}

fn parse_volume_muted_expr(expr: &Expr, ctx: &ExprLowerContext) -> Option<Expr> {
    let res = ctx.resolve_expr(expr);
    if let Some(v) = crate::expr::const_fold::eval_const_float_with_ctx(res, ctx) {
        return Some(Expr::BoolLit(v == 0.0, expr.span()));
    }
    if let Expr::IfExpr { cond, then_branch, else_branch, .. } = res {
        let t_v = then_branch.last().and_then(|s| match s {
            Stmt::Expr(e) => crate::expr::const_fold::eval_const_float_with_ctx(e, ctx),
            _ => None,
        });
        let e_v = else_branch.last().and_then(|s| match s {
            Stmt::Expr(e) => crate::expr::const_fold::eval_const_float_with_ctx(e, ctx),
            _ => None,
        });
        if t_v == Some(0.0) && e_v.is_some_and(|v| v > 0.0) {
            return Some((**cond).clone());
        }
    }
    None
}

fn unwrap_android_uri_expr(expr: &Expr, ctx: &ExprLowerContext) -> Expr {
    let res = ctx.resolve_expr(expr);
    if let Expr::Call { callee, args, .. } = res {
        match callee.as_ref() {
            Expr::Member { target, name, .. } => {
                if name == "parse" && matches!(target.as_ref(), Expr::Ident(t, _) if t == "Uri") {
                    if let Some(first) = args.first() {
                        return ctx.resolve_expr(&first.value).clone();
                    }
                }
                if name == "toUri" && args.is_empty() {
                    return ctx.resolve_expr(target).clone();
                }
            }
            Expr::Ident(n, _) if n == "toUri" => {
                if let Some(first) = args.first() {
                    return ctx.resolve_expr(&first.value).clone();
                }
            }
            _ => {}
        }
    }
    res.clone()
}

fn parse_exo_media_item_expr(
    expr: &Expr,
    spec: &mut crate::expr::ExoPlayerSpec,
    ctx: &ExprLowerContext,
) {
    let res = ctx.resolve_expr(expr);
    let Expr::Call { callee, args, .. } = res else {
        return;
    };
    if let Expr::Member { target, name, .. } = callee.as_ref() {
        if name == "fromUri" && matches!(target.as_ref(), Expr::Ident(t, _) if t == "MediaItem") {
            if let Some(first) = args.first() {
                spec.src = Some(unwrap_android_uri_expr(&first.value, ctx));
            }
            return;
        }
    }
    walk_media_item_builder_chain(res, spec, ctx);
}

fn walk_media_item_builder_chain(
    expr: &Expr,
    spec: &mut crate::expr::ExoPlayerSpec,
    ctx: &ExprLowerContext,
) {
    let Expr::Call { callee, args, trailing_lambda, .. } = ctx.resolve_expr(expr) else {
        return;
    };
    if let Expr::Member { target, name, .. } = callee.as_ref() {
        walk_media_item_builder_chain(target, spec, ctx);
        match name.as_str() {
            "setUri" => {
                if let Some(first) = args.first() {
                    spec.src = Some(unwrap_android_uri_expr(&first.value, ctx));
                }
            }
            "setMediaMetadata" => {
                if let Some(first) = args.first() {
                    walk_media_metadata_builder_chain(&first.value, spec, ctx);
                }
            }
            "apply" | "also" => {
                if let Some(tl) = trailing_lambda {
                    for s in &tl.body {
                        if let Stmt::Expr(e) = s {
                            walk_media_item_builder_chain(e, spec, ctx);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn walk_media_metadata_builder_chain(
    expr: &Expr,
    spec: &mut crate::expr::ExoPlayerSpec,
    ctx: &ExprLowerContext,
) {
    let Expr::Call { callee, args, trailing_lambda, .. } = ctx.resolve_expr(expr) else {
        return;
    };
    let push_field = |spec: &mut crate::expr::ExoPlayerSpec, key: &str, val: Expr| {
        spec.media_session_fields.retain(|(k, _)| k != key);
        spec.media_session_fields.push((key.to_string(), val));
    };
    match callee.as_ref() {
        Expr::Member { target, name, .. } => {
            walk_media_metadata_builder_chain(target, spec, ctx);
            match name.as_str() {
                "setTitle" | "setDisplayTitle" => {
                    if let Some(first) = args.first() {
                        push_field(spec, "title", ctx.resolve_expr(&first.value).clone());
                    }
                }
                "setArtist" | "setAlbumArtist" => {
                    if let Some(first) = args.first() {
                        push_field(spec, "artist", ctx.resolve_expr(&first.value).clone());
                    }
                }
                "setAlbumTitle" => {
                    if let Some(first) = args.first() {
                        push_field(spec, "album", ctx.resolve_expr(&first.value).clone());
                    }
                }
                "setArtworkUri" => {
                    if let Some(first) = args.first() {
                        push_field(spec, "artwork", unwrap_android_uri_expr(&first.value, ctx));
                    }
                }
                "apply" | "also" => {
                    if let Some(tl) = trailing_lambda {
                        for s in &tl.body {
                            if let Stmt::Expr(e) = s {
                                walk_media_metadata_builder_chain(e, spec, ctx);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Expr::Ident(name, _) => match name.as_str() {
            "setTitle" | "setDisplayTitle" => {
                if let Some(first) = args.first() {
                    push_field(spec, "title", ctx.resolve_expr(&first.value).clone());
                }
            }
            "setArtist" | "setAlbumArtist" => {
                if let Some(first) = args.first() {
                    push_field(spec, "artist", ctx.resolve_expr(&first.value).clone());
                }
            }
            "setAlbumTitle" => {
                if let Some(first) = args.first() {
                    push_field(spec, "album", ctx.resolve_expr(&first.value).clone());
                }
            }
            "setArtworkUri" => {
                if let Some(first) = args.first() {
                    push_field(spec, "artwork", unwrap_android_uri_expr(&first.value, ctx));
                }
            }
            _ => {}
        },
        _ => {}
    }
}

fn absorb_exo_player_effect_stmts(stmts: &[Stmt], ctx: &mut ExprLowerContext) {
    let mut local_listeners: std::collections::BTreeMap<String, Expr> =
        std::collections::BTreeMap::new();
    for stmt in stmts {
        if let Stmt::Prop(p) = stmt {
            if let Some(init @ Expr::ObjectLiteral { .. }) = &p.init {
                local_listeners.insert(p.name.clone(), init.clone());
            }
        }
    }
    let player_names: Vec<String> = ctx.exo_players.keys().cloned().collect();
    for pname in player_names {
        let mut cloned_spec = ctx.exo_players.get(&pname).cloned().unwrap_or_default();
        apply_exo_player_config_stmts(
            stmts,
            Some(&pname),
            &mut local_listeners,
            &mut cloned_spec,
            ctx,
        );
        ctx.exo_players.insert(pname, cloned_spec);
    }
}

fn absorb_exo_player_only_launched_effect(stmts: &[Stmt], ctx: &mut ExprLowerContext) -> bool {
    if stmts.is_empty() || ctx.exo_players.is_empty() {
        return false;
    }
    let all_exo = stmts.iter().all(|stmt| match stmt {
        Stmt::Expr(Expr::Call { callee, .. }) => {
            if let Expr::Member { target, name, .. } = callee.as_ref() {
                matches!(target.as_ref(), Expr::Ident(id, _) if ctx.exo_players.contains_key(id))
                    && matches!(
                        name.as_str(),
                        "setMediaItem"
                            | "addMediaItem"
                            | "setMediaItems"
                            | "prepare"
                            | "addListener"
                    )
            } else {
                false
            }
        }
        _ => false,
    });
    if all_exo {
        absorb_exo_player_effect_stmts(stmts, ctx);
        return true;
    }
    false
}

fn resolve_exo_player_targets_and_hooks(
    stmts: &[Stmt],
    ctx: &mut ExprLowerContext,
    hooks: &mut ExtractedHooks,
) {
    let mut player_ids: std::collections::BTreeMap<String, String> =
        std::collections::BTreeMap::new();
    let mut used_imperatively: BTreeSet<String> = BTreeSet::new();
    scan_stmts_for_exo_players(stmts, ctx, false, &mut player_ids, &mut used_imperatively);

    for (var, spec) in &mut ctx.exo_players {
        if let Some(explicit_id) = player_ids.get(var) {
            spec.target_node_id = explicit_id.clone();
        }
        if used_imperatively.contains(var) {
            spec.used_imperatively = true;
            let quoted = crate::expr::quote_js_string(&spec.target_node_id);
            hooks.hook_lines.push(format!("  const {var} = useVideo({quoted});"));
            hooks.handle_vars.insert(var.clone(), ("exo_player".to_string(), quoted));
        }
    }
}

fn scan_stmts_for_exo_players(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
    in_handler: bool,
    player_ids: &mut std::collections::BTreeMap<String, String>,
    used_imperatively: &mut BTreeSet<String>,
) {
    for stmt in stmts {
        match stmt {
            Stmt::Prop(p) => {
                if let Some(init) = &p.init {
                    scan_expr_for_exo_players(init, ctx, in_handler, player_ids, used_imperatively);
                }
            }
            Stmt::Assign { target, value, .. } => {
                if in_handler {
                    if let Expr::Member { target: recv, .. } = target {
                        if let Expr::Ident(id, _) = recv.as_ref() {
                            if ctx.exo_players.contains_key(id) {
                                used_imperatively.insert(id.clone());
                            }
                        }
                    }
                }
                scan_expr_for_exo_players(target, ctx, in_handler, player_ids, used_imperatively);
                scan_expr_for_exo_players(value, ctx, in_handler, player_ids, used_imperatively);
            }
            Stmt::Expr(e) => {
                scan_expr_for_exo_players(e, ctx, in_handler, player_ids, used_imperatively);
            }
            Stmt::If { cond, then_branch, else_branch, .. } => {
                scan_expr_for_exo_players(cond, ctx, in_handler, player_ids, used_imperatively);
                scan_stmts_for_exo_players(
                    then_branch,
                    ctx,
                    in_handler,
                    player_ids,
                    used_imperatively,
                );
                scan_stmts_for_exo_players(
                    else_branch,
                    ctx,
                    in_handler,
                    player_ids,
                    used_imperatively,
                );
            }
            Stmt::When { subject, branches, .. } => {
                if let Some(s) = subject {
                    scan_expr_for_exo_players(s, ctx, in_handler, player_ids, used_imperatively);
                }
                for b in branches {
                    scan_stmts_for_exo_players(
                        &b.body,
                        ctx,
                        in_handler,
                        player_ids,
                        used_imperatively,
                    );
                }
            }
            Stmt::For { iterable, body, .. } => {
                scan_expr_for_exo_players(iterable, ctx, in_handler, player_ids, used_imperatively);
                scan_stmts_for_exo_players(body, ctx, in_handler, player_ids, used_imperatively);
            }
            Stmt::While { cond, body, .. } => {
                scan_expr_for_exo_players(cond, ctx, in_handler, player_ids, used_imperatively);
                scan_stmts_for_exo_players(body, ctx, in_handler, player_ids, used_imperatively);
            }
            Stmt::Return { value: Some(v), .. } => {
                scan_expr_for_exo_players(v, ctx, in_handler, player_ids, used_imperatively);
            }
            _ => {}
        }
    }
}

fn scan_expr_for_exo_players(
    expr: &Expr,
    ctx: &ExprLowerContext,
    in_handler: bool,
    player_ids: &mut std::collections::BTreeMap<String, String>,
    used_imperatively: &mut BTreeSet<String>,
) {
    match expr {
        Expr::Call { callee, args, trailing_lambda, .. } => {
            if in_handler {
                if let Expr::Member { target, .. } = callee.as_ref() {
                    if let Expr::Ident(id, _) = target.as_ref() {
                        if ctx.exo_players.contains_key(id) {
                            used_imperatively.insert(id.clone());
                        }
                    }
                }
            }
            if let Expr::Ident(fn_name, _) = callee.as_ref() {
                if fn_name == "PlayerSurface" {
                    if let Some(p_expr) = crate::lower::styles::find_arg(args, "player", Some(0)) {
                        if let Expr::Ident(pvar, _) = p_expr {
                            if let Some(id_str) = extract_call_or_modifier_static_id(args, ctx) {
                                player_ids.insert(pvar.clone(), id_str);
                            }
                        }
                    }
                } else if fn_name == "AndroidView" {
                    if let Some(pvar) =
                        extract_player_var_from_android_view(args, trailing_lambda.as_deref())
                    {
                        if let Some(id_str) = extract_call_or_modifier_static_id(args, ctx) {
                            player_ids.insert(pvar, id_str);
                        }
                    }
                }
            }
            let callee_is_event_mod = matches!(
                callee.as_ref(),
                Expr::Member { name, .. }
                    if matches!(
                        name.as_str(),
                        "clickable"
                            | "combinedClickable"
                            | "toggleable"
                            | "selectable"
                            | "pointerInput"
                            | "onClick"
                            | "onTap"
                            | "Clickable"
                            | "Url"
                    )
            ) || matches!(
                callee.as_ref(),
                Expr::Ident(n, _) if n == "LinkInteractionListener"
            );
            scan_expr_for_exo_players(callee, ctx, in_handler, player_ids, used_imperatively);
            for arg in args {
                let arg_is_handler = in_handler
                    || callee_is_event_mod
                    || arg.name.as_deref().is_some_and(|n| n.starts_with("on") || n == "execute");
                scan_expr_for_exo_players(
                    &arg.value,
                    ctx,
                    arg_is_handler,
                    player_ids,
                    used_imperatively,
                );
            }
            if let Some(tl) = trailing_lambda {
                scan_stmts_for_exo_players(
                    &tl.body,
                    ctx,
                    in_handler || callee_is_event_mod,
                    player_ids,
                    used_imperatively,
                );
            }
        }
        Expr::Lambda(lam) => {
            scan_stmts_for_exo_players(&lam.body, ctx, in_handler, player_ids, used_imperatively);
        }
        Expr::Member { target, .. } | Expr::Unary { expr: target, .. } => {
            scan_expr_for_exo_players(target, ctx, in_handler, player_ids, used_imperatively);
        }
        Expr::Binary { left, right, .. } | Expr::Index { target: left, index: right, .. } => {
            scan_expr_for_exo_players(left, ctx, in_handler, player_ids, used_imperatively);
            scan_expr_for_exo_players(right, ctx, in_handler, player_ids, used_imperatively);
        }
        Expr::IfExpr { cond, then_branch, else_branch, .. } => {
            scan_expr_for_exo_players(cond, ctx, in_handler, player_ids, used_imperatively);
            scan_stmts_for_exo_players(then_branch, ctx, in_handler, player_ids, used_imperatively);
            scan_stmts_for_exo_players(else_branch, ctx, in_handler, player_ids, used_imperatively);
        }
        _ => {}
    }
}

fn extract_call_or_modifier_static_id(args: &[CallArg], ctx: &ExprLowerContext) -> Option<String> {
    for arg in args {
        if matches!(arg.name.as_deref(), Some("id" | "debugId")) {
            if let Expr::StringLit(s, _) = ctx.resolve_expr(&arg.value) {
                return Some(s.clone());
            }
        }
    }
    let mod_expr = crate::lower::styles::find_arg(args, "modifier", None)?;
    extract_modifier_static_id(mod_expr, ctx)
}

fn extract_modifier_static_id(expr: &Expr, ctx: &ExprLowerContext) -> Option<String> {
    let Expr::Call { callee, args, .. } = ctx.resolve_expr(expr) else {
        return None;
    };
    if let Expr::Member { target, name, .. } = callee.as_ref() {
        if matches!(name.as_str(), "id" | "testTag") {
            if let Some(first) = args.first() {
                if let Expr::StringLit(s, _) = ctx.resolve_expr(&first.value) {
                    return Some(s.clone());
                }
            }
        }
        if name == "then" {
            if let Some(first) = args.first() {
                if let Some(found) = extract_modifier_static_id(&first.value, ctx) {
                    return Some(found);
                }
            }
        }
        return extract_modifier_static_id(target, ctx);
    }
    None
}

fn extract_player_var_from_android_view(
    args: &[CallArg],
    trailing_lambda: Option<&crate::ast::LambdaExpr>,
) -> Option<String> {
    for arg in args {
        if matches!(arg.name.as_deref(), None | Some("factory" | "update")) {
            if let Expr::Lambda(lam) = &arg.value {
                if let Some(p) = find_player_assign_in_stmts(&lam.body) {
                    return Some(p);
                }
            }
        }
    }
    if let Some(tl) = trailing_lambda {
        if let Some(p) = find_player_assign_in_stmts(&tl.body) {
            return Some(p);
        }
    }
    None
}

fn find_player_assign_in_stmts(stmts: &[Stmt]) -> Option<String> {
    for stmt in stmts {
        match stmt {
            Stmt::Assign { target, value: Expr::Ident(pvar, _), .. } => {
                let is_player = match target {
                    Expr::Ident(n, _) => n == "player",
                    Expr::Member { name, .. } => name == "player",
                    _ => false,
                };
                if is_player {
                    return Some(pvar.clone());
                }
            }
            Stmt::Prop(p) => {
                if let Some(init) = &p.init {
                    if let Some(found) = find_player_assign_in_expr(init) {
                        return Some(found);
                    }
                }
            }
            Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => {
                if let Some(found) = find_player_assign_in_expr(e) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

fn find_player_assign_in_expr(expr: &Expr) -> Option<String> {
    if let Expr::Call { callee, trailing_lambda: Some(tl), .. } = expr {
        if let Expr::Member { target, name, .. } = callee.as_ref() {
            if matches!(name.as_str(), "apply" | "also") {
                if let Some(found) = find_player_assign_in_stmts(&tl.body) {
                    return Some(found);
                }
            }
            return find_player_assign_in_expr(target);
        }
    }
    None
}

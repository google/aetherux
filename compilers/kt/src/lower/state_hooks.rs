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
                    if let Expr::Call { trailing_lambda: Some(tl), .. } = expr {
                        extract_hooks_from_stmts(&tl.body, ctx, hooks, false);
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

fn scan_expr_for_focus_requester(
    expr: &Expr,
    ctx: &ExprLowerContext,
    hooks: &mut ExtractedHooks,
) {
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

    // 2. Call-based hooks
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
                    let (key, init_js) = extract_keyed_state_args(&prop.name, args, ctx);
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
                    if args.last().is_some_and(|a| ctx.is_int_expr(&a.value)) {
                        ctx.int_vars.insert(clean_key.clone());
                        ctx.int_vars.insert(prop.name.clone());
                    }
                    if prop.name != clean_key {
                        ctx.aliases.insert(prop.name.clone(), clean_key);
                    }
                    return true;
                }
                "rememberStorageState" | "rememberPersistentState" | "rememberStorage" => {
                    let (key, init_js) = extract_keyed_state_args(&prop.name, args, ctx);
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
                    if args.last().is_some_and(|a| ctx.is_int_expr(&a.value)) {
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
                    if let Some(tl) = trailing_lambda {
                        if let Some(Stmt::Expr(inner_expr)) = tl.body.last() {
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
                                crate::expr::comprehensions::lower_lambda_expr_body(&tl.body, ctx)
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
                    hooks.hook_lines.push(format!(
                        "  const [{id_str}, {{loading: {id_str}_loading, error: {id_str}_error}}] = useQuery('{id_str}', {url_js});"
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
        }
    }

    // 3. Local lambda helper (`val onDrop = { col: Int -> ... }`) or local `Modifier` variable
    if matches!(init, Expr::Lambda(_)) || crate::lower::modifiers::is_modifier_expr(init, ctx) {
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
            if fn_name == "LaunchedEffect" {
                if let Some(tl) = trailing_lambda {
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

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

//! Extracts SwiftUI property wrappers (`@State`, `@Binding`, `@AppStorage`,
//! `@SceneStorage`, `@Environment`, `@AetherQuery`, `@AetherEntity`,
//! `@AetherEntitySet`, `@AetherExperiment`, `@AetherTool`, `@AetherMcpApp`),
//! stored/computed properties on `struct ...: View`, and lifecycle modifiers
//! (`.onAppear`, `.onDisappear`, `.onChange`, `.task`) into canonical TSX hooks.

use crate::ast::{
    CallArg, ClosureExpr, ClosureParam, ConditionItem, Expr, PropDecl, Stmt, StructDecl,
};
use crate::expr::comprehensions::lower_closure_expr_body;
use crate::expr::const_fold::eval_const_float;
use crate::expr::i18n::expr_needs_translation;
use crate::expr::ExprLowerContext;
use crate::lower::actions::lower_action_stmt_block_with_mode;
use crate::lower::styles::find_arg;
use crate::workspace::uppercase_first;
use std::collections::{BTreeMap, BTreeSet};

/// Extracted hook and state metadata for a SwiftUI `View` struct or `@ViewBuilder func`.
#[derive(Clone, Debug, Default)]
pub struct ExtractedHooks {
    pub needs_translation: bool,
    pub needs_window_dims: bool,
    pub hook_lines: Vec<String>,
    pub derived_lines: Vec<String>,
    pub effect_lines: Vec<String>,
    /// Canonical state keys (`count`, `theme`, `todoList`, etc.).
    pub state_keys: BTreeSet<String>,
    /// Maps Swift property name -> canonical state identifier in TSX (`storedTheme` -> `theme`).
    pub var_to_state_ident: BTreeMap<String, String>,
    /// `@Binding` property names on child `View` structs (`isOn` -> `props.onIsOnChange`).
    pub binding_vars: BTreeSet<String>,
    /// Maps entity state variable name -> `(update_fn, remove_fn)`.
    pub entity_vars: BTreeMap<String, (String, String)>,
    /// Maps media/dialog/auth/notifications handle variable name -> `(kind, target_id_js)`.
    pub handle_vars: BTreeMap<String, (String, String)>,
    /// Child `View` struct stored properties as `(js_name, prop_name, default_js)`, emitted as a
    /// destructured parameter (`function Card({title, tint = 'red'}: any)`) so the JSX backend
    /// binds props statically, exactly as for a hand-written TSX component.
    pub prop_params: Vec<(String, String, Option<String>)>,
    /// Initial lowered JS values for `@State` variables (`draggedIdx` -> `"-1"`).
    pub state_inits: BTreeMap<String, String>,
    /// `@State` path variables bound to `NavigationStack(path: $path)` (`path` -> `"/home"`).
    pub nav_path_vars: BTreeMap<String, String>,
    /// `@FocusState` variables bound via `.focused($var)` (`isInputFocused` -> `"focus_target"`).
    pub focus_vars: BTreeMap<String, String>,
    /// Enum/value-typed `@FocusState` bindings via `.focused($var, equals: .email)`
    /// (`("focusedField", "email")` -> `"focus_focusedField_email"`).
    pub focus_value_vars: BTreeMap<(String, String), String>,
    /// iOS 26 WebKit `@State private var page = WebPage()` handles -> what the screen loads into
    /// them (`page.load(html:baseURL:)` / `page.load(URLRequest(url:))` in `.onAppear` / `.task`),
    /// for `WebView(page)` -> `<iframe srcDoc>` / `<iframe src>`.
    pub web_pages: BTreeMap<String, WebPageSource>,
}

/// What a `WebPage` handle loads (`ExtractedHooks::web_pages`).
#[derive(Clone, Debug, Default)]
pub enum WebPageSource {
    /// Declared but never loaded: `WebView(page)` renders an empty frame.
    #[default]
    Unloaded,
    /// `page.load(html: "...", baseURL: ...)`.
    Html(Expr),
    /// `page.load(URLRequest(url: URL(string: "...")!))`.
    Url(Expr),
}

impl ExtractedHooks {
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

    pub fn is_state_var(&self, name: &str) -> bool {
        let resolved = self.resolve_state_ident(name);
        self.state_keys.contains(resolved) || self.var_to_state_ident.contains_key(name)
    }

    pub fn setter_for(&self, name: &str) -> String {
        let ident = self.resolve_state_ident(name);
        format!("set{}", uppercase_first(ident))
    }

    pub fn binding_callback_for(name: &str) -> String {
        format!("on{}Change", uppercase_first(name))
    }
}

fn is_valid_js_ident(s: &str) -> bool {
    !s.is_empty()
        && crate::expr::js_safe_ident(s) == s
        && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Extracts all property-wrapper hooks, component props, computed getters, and lifecycle
/// modifiers from a SwiftUI `View` `StructDecl`.
pub fn extract_hooks_from_view_struct(
    view: &StructDecl,
    is_entry_screen: bool,
    ctx: &mut ExprLowerContext,
    hooks: &mut ExtractedHooks,
) {
    // 1. Register same-struct `@ViewBuilder` computed properties & methods, plus non-View helper
    //    methods
    for prop in &view.properties {
        if prop.name == "body" {
            continue;
        }
        let is_vb_prop = prop.getter.is_some()
            && (prop.has_attribute("ViewBuilder")
                || prop
                    .type_ann
                    .as_deref()
                    .is_some_and(|t| t == "some View" || t == "some SwiftUI.View"));
        if is_vb_prop {
            ctx.view_helpers
                .insert(prop.name.clone(), crate::expr::ViewHelperDecl::ComputedProp(prop.clone()));
        }
    }
    for m in &view.methods {
        if m.is_init {
            continue;
        }
        if m.is_view_builder() {
            ctx.view_helpers.insert(m.name.clone(), crate::expr::ViewHelperDecl::Func(m.clone()));
        } else {
            ctx.helper_funcs.insert(m.name.clone(), m.clone());
        }
    }

    // 2. Pre-scan `body` (and same-struct `@ViewBuilder` helpers) for `NavigationStack(path:
    //    $path)` and `.focused($var)` so path `@State` properties lower to `const router =
    //    useRouter();` and `@FocusState` variables map to their target input's DOM `id`.
    if let Some(body) = view.body_property() {
        if let Some(stmts) = &body.getter {
            collect_nav_path_vars_from_stmts(stmts, hooks);
            collect_focus_vars_from_stmts(stmts, hooks);
        }
    }
    let pre_vb_helpers: Vec<crate::expr::ViewHelperDecl> =
        ctx.view_helpers.values().cloned().collect();
    for vh in &pre_vb_helpers {
        match vh {
            crate::expr::ViewHelperDecl::ComputedProp(p) => {
                if let Some(stmts) = &p.getter {
                    collect_nav_path_vars_from_stmts(stmts, hooks);
                    collect_focus_vars_from_stmts(stmts, hooks);
                }
            }
            crate::expr::ViewHelperDecl::Func(f) => {
                collect_nav_path_vars_from_stmts(&f.body, hooks);
                collect_focus_vars_from_stmts(&f.body, hooks);
            }
        }
    }

    // 3. Process stored & property-wrapped declarations first
    let mut init_fallbacks: BTreeMap<String, Expr> = BTreeMap::new();
    if let Some(init_fn) = view.methods.iter().find(|m| m.is_init && m.params.is_empty()) {
        for st in &init_fn.body {
            if let Stmt::Assign { target, value, .. } = st {
                let target_name = match target {
                    Expr::Ident(n, _) => Some(n.as_str()),
                    Expr::Member { target: t, name, .. }
                        if matches!(t.as_ref(), Expr::SelfRef(_)) =>
                    {
                        Some(name.as_str())
                    }
                    _ => None,
                };
                if let Some(raw_n) = target_name {
                    let clean_n = raw_n.strip_prefix('_').unwrap_or(raw_n);
                    let unwrapped_val = match value {
                        Expr::Call { callee, args, .. }
                            if matches!(callee.as_ref(), Expr::Ident(cn, _) if cn == "State")
                                && !args.is_empty() =>
                        {
                            args[0].value.clone()
                        }
                        other => other.clone(),
                    };
                    init_fallbacks.insert(clean_n.to_string(), unwrapped_val);
                }
            }
        }
    }
    for prop in &view.properties {
        if prop.name == "body" || ctx.view_helpers.contains_key(&prop.name) {
            continue;
        }
        if prop.getter.is_some() {
            continue;
        }
        let mut effective_prop = prop.clone();
        let is_empty_array =
            matches!(&effective_prop.init, Some(Expr::ArrayLit(items, _)) if items.is_empty());
        if effective_prop.init.is_none() || is_empty_array {
            if let Some(fb) = init_fallbacks.get(&prop.name) {
                effective_prop.init = Some(fb.clone());
            }
        }
        resolve_key_path_wrapper_args(&mut effective_prop, view);
        process_struct_stored_prop(&effective_prop, is_entry_screen, ctx, hooks);
    }

    // 3. Process computed non-View properties (`var visibleItems: [TodoItem] { ... }`)
    for prop in &view.properties {
        if prop.name == "body" || ctx.view_helpers.contains_key(&prop.name) {
            continue;
        }
        if let Some(getter) = &prop.getter {
            if getter.iter().any(stmt_needs_translation) {
                hooks.needs_translation = true;
            }
            let val_js = lower_closure_expr_body(getter, ctx);
            let js_id = crate::expr::js_safe_ident(&prop.name);
            if let Some(inner) =
                val_js.strip_prefix("(() => {").and_then(|s| s.strip_suffix("})()"))
            {
                let fn_name = format!("__get_{js_id}");
                hooks.derived_lines.push(format!("  function {fn_name}() {{ {} }}", inner.trim()));
                hooks.derived_lines.push(format!("  const {js_id} = {fn_name}();"));
            } else {
                hooks.derived_lines.push(format!("  const {js_id} = {val_js};"));
            }
            ctx.local_vars.insert(prop.name.clone());
            ctx.top_level_derived_vars.insert(prop.name.clone());
            if prop.type_ann.as_deref().is_some_and(|t| t.starts_with('[') && !t.contains(':')) {
                ctx.list_vars.insert(prop.name.clone());
            }
            if matches!(prop.type_ann.as_deref(), Some("Int" | "Int64" | "Int32")) {
                ctx.int_vars.insert(prop.name.clone());
            }
            if prop.type_ann.as_deref() == Some("String") {
                ctx.string_vars.insert(prop.name.clone());
            }
        }
    }

    // 4. Scan `body` (and same-struct `@ViewBuilder` helpers) for `.onAppear`, `.onChange`,
    //    `.task`, `String(localized:)`, and `GeometryReader`!
    if let Some(body) = view.body_property() {
        if let Some(stmts) = &body.getter {
            extract_hooks_and_effects_from_stmts(stmts, ctx, hooks, true);
        }
    }
    let vb_helpers: Vec<crate::expr::ViewHelperDecl> = ctx.view_helpers.values().cloned().collect();
    for vh in &vb_helpers {
        match vh {
            crate::expr::ViewHelperDecl::ComputedProp(p) => {
                if let Some(stmts) = &p.getter {
                    if stmts.iter().any(stmt_needs_translation) {
                        hooks.needs_translation = true;
                    }
                }
            }
            crate::expr::ViewHelperDecl::Func(f) => {
                if f.body.iter().any(stmt_needs_translation) {
                    hooks.needs_translation = true;
                }
            }
        }
    }
}

/// A property wrapper's arguments can't read the view's other properties in Swift, so a data
/// wrapper whose argument follows screen state names it by key path:
/// `@AetherEntity("product", id: \ProductScreen.productId)`. Rewrites each `\Root.member` (or
/// `\.member`) argument into the member itself: a computed property's single expression (so it
/// needs no hoisting ahead of the hook), or the stored property.
fn resolve_key_path_wrapper_args(prop: &mut PropDecl, view: &StructDecl) {
    for attr in &mut prop.attributes {
        if !matches!(attr.name.as_str(), "AetherEntity" | "AetherQuery" | "AetherEntitySet") {
            continue;
        }
        for arg in &mut attr.args {
            let Expr::KeyPath { root, path, span } = &arg.value else {
                continue;
            };
            if path.len() != 1 || root.as_deref().is_some_and(|r| r != view.name && r != "Self") {
                continue;
            }
            let member = &path[0];
            let computed = view.properties.iter().find(|p| &p.name == member).and_then(|p| match p
                .getter
                .as_deref()
            {
                Some([Stmt::Expr(e)]) | Some([Stmt::Return { value: Some(e), .. }]) => {
                    Some(e.clone())
                }
                _ => None,
            });
            arg.value = computed.unwrap_or_else(|| Expr::Ident(member.clone(), *span));
        }
    }
}

fn process_struct_stored_prop(
    prop: &PropDecl,
    is_entry_screen: bool,
    ctx: &mut ExprLowerContext,
    hooks: &mut ExtractedHooks,
) {
    record_prop_type_hints(prop, &prop.name, ctx);

    // 0. `@FocusState` -> Imperative focus handle mapped to target element `id` via
    //    `.focused($var)`.
    if prop.has_attribute("FocusState") {
        hooks.focus_vars.entry(prop.name.clone()).or_insert_with(|| format!("focus_{}", prop.name));
        return;
    }

    // 1. `@State` / `@StateObject`
    if prop.has_attribute("State") || prop.has_attribute("StateObject") {
        // `@State private var page = WebPage()`: a WebKit page handle, not screen state. What it
        // loads is collected from `.onAppear` / `.task` and lowered onto `WebView(page)`.
        if matches!(&prop.init, Some(Expr::Call { callee, .. })
            if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "WebPage"))
        {
            hooks.web_pages.entry(prop.name.clone()).or_default();
            ctx.local_vars.insert(prop.name.clone());
            return;
        }
        if hooks.nav_path_vars.contains_key(&prop.name) {
            if let Some(Expr::ArrayLit(items, _)) = &prop.init {
                if let Some(Expr::StringLit(first_path, _)) = items.first() {
                    hooks.nav_path_vars.insert(prop.name.clone(), first_path.clone());
                }
            }
            let router_hook = "  const router = useRouter();".to_string();
            if !hooks.hook_lines.contains(&router_hook) {
                hooks.hook_lines.push(router_hook);
            }
            return;
        }
        let init_js = prop
            .init
            .as_ref()
            .map(|e| ctx.lower_expr(e))
            .unwrap_or_else(|| default_init_for_type(prop.type_ann.as_deref()));
        let key = crate::expr::js_safe_ident(&prop.name);
        let setter = format!("set{}", uppercase_first(&key));
        hooks.hook_lines.push(format!("  const [{key}, {setter}] = useState({init_js});"));
        hooks.state_keys.insert(key.clone());
        hooks.state_inits.insert(prop.name.clone(), init_js.clone());
        hooks.state_inits.insert(key.clone(), init_js);
        hooks.var_to_state_ident.insert(prop.name.clone(), key);
        return;
    }

    // 2. `@AppStorage("key")` -> `useStorage(...)`
    if let Some(attr) = prop.find_attribute("AppStorage") {
        let raw_key = attr
            .args
            .first()
            .and_then(|a| match &a.value {
                Expr::StringLit(s, _) => Some(s.clone()),
                _ => None,
            })
            .unwrap_or_else(|| prop.name.clone());
        let clean_key = raw_key.strip_prefix("storage.").unwrap_or(&raw_key).to_string();
        let state_ident = if is_valid_js_ident(&clean_key) {
            clean_key
        } else {
            crate::expr::js_safe_ident(&prop.name)
        };
        let init_js = prop
            .init
            .as_ref()
            .map(|e| ctx.lower_expr(e))
            .unwrap_or_else(|| default_init_for_type(prop.type_ann.as_deref()));
        let setter = format!("set{}", uppercase_first(&state_ident));
        hooks
            .hook_lines
            .push(format!("  const [{state_ident}, {setter}] = useStorage({init_js});"));
        hooks.state_keys.insert(state_ident.clone());
        hooks.var_to_state_ident.insert(prop.name.clone(), state_ident.clone());
        record_prop_type_hints(prop, &state_ident, ctx);
        if prop.name != state_ident {
            ctx.aliases.insert(prop.name.clone(), state_ident);
        }
        return;
    }

    // 3. `@SceneStorage("key")` -> `useSession(...)`
    if let Some(attr) = prop.find_attribute("SceneStorage") {
        let raw_key = attr
            .args
            .first()
            .and_then(|a| match &a.value {
                Expr::StringLit(s, _) => Some(s.clone()),
                _ => None,
            })
            .unwrap_or_else(|| prop.name.clone());
        let clean_key = raw_key.strip_prefix("session.").unwrap_or(&raw_key).to_string();
        let state_ident = if is_valid_js_ident(&clean_key) {
            clean_key
        } else {
            crate::expr::js_safe_ident(&prop.name)
        };
        let init_js = prop
            .init
            .as_ref()
            .map(|e| ctx.lower_expr(e))
            .unwrap_or_else(|| default_init_for_type(prop.type_ann.as_deref()));
        let setter = format!("set{}", uppercase_first(&state_ident));
        // An optional with no default (`var id: String?`) only reads the session value; it seeds
        // no initial state.
        let optional_unset = prop.init.is_none()
            && prop.type_ann.as_deref().is_some_and(|t| t.trim().ends_with('?'));
        let init_arg = if optional_unset { String::new() } else { init_js };
        hooks
            .hook_lines
            .push(format!("  const [{state_ident}, {setter}] = useSession({init_arg});"));
        hooks.state_keys.insert(state_ident.clone());
        hooks.var_to_state_ident.insert(prop.name.clone(), state_ident.clone());
        record_prop_type_hints(prop, &state_ident, ctx);
        if prop.name != state_ident {
            ctx.aliases.insert(prop.name.clone(), state_ident);
        }
        return;
    }

    // 4. `@Binding var isOn: Bool`
    if prop.has_attribute("Binding") {
        hooks.binding_vars.insert(prop.name.clone());
        ctx.binding_props.insert(prop.name.clone());
        if !is_entry_screen {
            let js_id = crate::expr::js_safe_ident(&prop.name);
            let cb_name = ExtractedHooks::binding_callback_for(&prop.name);
            hooks.prop_params.push((js_id, prop.name.clone(), None));
            hooks.prop_params.push((cb_name.clone(), cb_name, None));
            ctx.local_vars.insert(prop.name.clone());
            ctx.top_level_derived_vars.insert(prop.name.clone());
        }
        return;
    }

    // 5. `@Environment(\.colorScheme)` / `\.locale` / `\.dismiss` / `\.openURL` /
    //    `\.layoutDirection`
    if let Some(attr) = prop.find_attribute("Environment") {
        let kp = attr.args.first().and_then(|a| match &a.value {
            Expr::KeyPath { path, .. } => path.last().map(String::as_str),
            Expr::StringLit(s, _) => Some(s.as_str()),
            _ => None,
        });
        match kp {
            Some("router" | "aetherRouter") => {
                hooks.hook_lines.push(format!("  const {} = useRouter();", prop.name));
                ctx.local_vars.insert(prop.name.clone());
                ctx.top_level_derived_vars.insert(prop.name.clone());
            }
            Some("aetherAuth" | "auth") => {
                hooks.hook_lines.push(format!("  const {} = useAuth();", prop.name));
                ctx.local_vars.insert(prop.name.clone());
                ctx.top_level_derived_vars.insert(prop.name.clone());
            }
            Some("aetherNotifications" | "notifications") => {
                hooks.hook_lines.push(format!("  const {} = useNotifications();", prop.name));
                ctx.local_vars.insert(prop.name.clone());
                ctx.top_level_derived_vars.insert(prop.name.clone());
            }
            Some("aetherI18n" | "localization" | "i18n") => {
                hooks.needs_translation = true;
                ctx.aliases.insert(prop.name.clone(), "i18n".to_string());
            }
            Some("colorScheme") => {
                hooks.hook_lines.push(format!("  const {} = useTheme();", prop.name));
                ctx.local_vars.insert(prop.name.clone());
                ctx.top_level_derived_vars.insert(prop.name.clone());
            }
            Some("locale") => {
                hooks.needs_translation = true;
                ctx.aliases.insert(prop.name.clone(), "i18n.language".to_string());
                ctx.aliases
                    .insert(format!("{}.identifier", prop.name), "i18n.language".to_string());
                ctx.aliases
                    .insert(format!("{}.languageCode", prop.name), "i18n.language".to_string());
            }
            Some("layoutDirection") => {
                hooks.needs_translation = true;
                // Reads as the `'ltr'` / `'rtl'` tag; `.leftToRight` / `.rightToLeft` compare to
                // it.
                ctx.aliases.insert(prop.name.clone(), "i18n.dir()".to_string());
                ctx.leading_dot_cases.insert("leftToRight".to_string(), "'ltr'".to_string());
                ctx.leading_dot_cases.insert("rightToLeft".to_string(), "'rtl'".to_string());
            }
            Some("dismiss") => {
                ctx.aliases.insert(prop.name.clone(), "Aether.router.back".to_string());
            }
            Some("openURL") => {
                ctx.aliases.insert(prop.name.clone(), "Aether.openUrl".to_string());
            }
            Some(other) => {
                ctx.aliases.insert(prop.name.clone(), format!("Aether.sys.{other}"));
            }
            None => {}
        }
        return;
    }

    // 6. `@AetherQuery("feed", url: "/api/feed", ...)`
    if let Some(attr) = prop.find_attribute("AetherQuery").or_else(|| prop.find_attribute("Query"))
    {
        let q_id = find_arg(&attr.args, "id", Some(0))
            .map(|e| ctx.lower_expr(e))
            .unwrap_or_else(|| format!("'{}'", prop.name));
        let url = find_arg(&attr.args, "url", Some(1))
            .map(|e| ctx.lower_expr(e))
            .unwrap_or_else(|| "'/api/data'".to_string());
        if let Some(Expr::StringLit(raw_id, _)) = find_arg(&attr.args, "id", Some(0)) {
            ctx.query_vars.insert(prop.name.clone(), raw_id.clone());
        }
        let mut opts_entries = Vec::new();
        for a in &attr.args {
            if let Some(lbl) = a.label.as_deref() {
                // `initialValue:` only exists so the Swift DSL stub type-checks in Xcode.
                if !matches!(lbl, "id" | "url" | "initialValue") {
                    opts_entries.push(format!("{lbl}: {}", ctx.lower_expr(&a.value)));
                }
            }
        }
        let call = if opts_entries.is_empty() {
            format!("useQuery({q_id}, {url})")
        } else {
            format!("useQuery({q_id}, {url}, {{{}}})", opts_entries.join(", "))
        };
        // `useQuery` returns `[rows, { loading, error, refetch }]`; the property is the rows.
        hooks.hook_lines.push(format!("  const [{}] = {call};", prop.name));
        ctx.local_vars.insert(prop.name.clone());
        ctx.top_level_derived_vars.insert(prop.name.clone());
        return;
    }

    // 7. `@AetherEntity("todo", id: itemId)`
    if let Some(attr) = prop.find_attribute("AetherEntity") {
        let etype = find_arg(&attr.args, "type", Some(0))
            .or_else(|| find_arg(&attr.args, "entityType", None))
            .map(|e| ctx.lower_expr(e))
            .unwrap_or_else(|| "'item'".to_string());
        let eid = find_arg(&attr.args, "id", Some(1))
            .map(|e| ctx.lower_expr(e))
            .unwrap_or_else(|| "'default'".to_string());
        let upd = format!("update{}", uppercase_first(&prop.name));
        let rem = format!("remove{}", uppercase_first(&prop.name));
        hooks
            .hook_lines
            .push(format!("  const [{}, {upd}, {rem}] = useEntity({etype}, {eid});", prop.name));
        hooks.entity_vars.insert(prop.name.clone(), (upd, rem));
        ctx.local_vars.insert(prop.name.clone());
        ctx.top_level_derived_vars.insert(prop.name.clone());
        return;
    }

    // 8. `@AetherEntitySet("catalog", fetchUrl: ..., entityType: ...)`
    if let Some(attr) = prop.find_attribute("AetherEntitySet") {
        let sid = find_arg(&attr.args, "id", Some(0))
            .map(|e| ctx.lower_expr(e))
            .unwrap_or_else(|| format!("'{}'", prop.name));
        if let Some(Expr::StringLit(raw_id, _)) = find_arg(&attr.args, "id", Some(0)) {
            ctx.entity_set_vars.insert(prop.name.clone(), raw_id.clone());
        }
        let mut opts_entries = Vec::new();
        for a in &attr.args {
            if let Some(lbl) = a.label.as_deref() {
                if !matches!(lbl, "id" | "initialValue") {
                    opts_entries.push(format!("{lbl}: {}", ctx.lower_expr(&a.value)));
                }
            }
        }
        // `useEntitySet` returns `[rows, { loading, error, refetch }]` like `useQuery`.
        hooks.hook_lines.push(format!(
            "  const [{}] = useEntitySet({sid}, {{{}}});",
            prop.name,
            opts_entries.join(", ")
        ));
        ctx.local_vars.insert(prop.name.clone());
        ctx.top_level_derived_vars.insert(prop.name.clone());
        return;
    }

    // 9. `@AetherExperiment("flag", fallback: false)`
    if let Some(attr) = prop.find_attribute("AetherExperiment") {
        let flag = find_arg(&attr.args, "name", Some(0))
            .map(|e| ctx.lower_expr(e))
            .unwrap_or_else(|| format!("'{}'", prop.name));
        let fb = find_arg(&attr.args, "fallback", Some(1))
            .map(|e| ctx.lower_expr(e))
            .unwrap_or_else(|| "false".to_string());
        hooks.hook_lines.push(format!("  const {} = useExperiment({flag}, {fb});", prop.name));
        ctx.local_vars.insert(prop.name.clone());
        ctx.top_level_derived_vars.insert(prop.name.clone());
        return;
    }

    // 10. `@AetherTool(...)`
    if let Some(attr) = prop.find_attribute("AetherTool") {
        let tool_call = lower_use_tool_call(&attr.args, ctx, hooks);
        hooks.hook_lines.push(format!("  {tool_call};"));
        return;
    }

    // 11. `@AetherMcpApp(...)`
    if let Some(attr) = prop.find_attribute("AetherMcpApp") {
        let entries: Vec<String> = attr
            .args
            .iter()
            .filter_map(|a| {
                let k = a.label.as_deref()?;
                Some(format!("{k}: {}", ctx.lower_expr(&a.value)))
            })
            .collect();
        hooks.hook_lines.push(format!(
            "  const {} = useMcpApp({{{}}});",
            prop.name,
            entries.join(", ")
        ));
        ctx.local_vars.insert(prop.name.clone());
        ctx.top_level_derived_vars.insert(prop.name.clone());
        return;
    }

    // 12. Plain stored property (`let title: String` or `let maxItems = 24`)
    if is_entry_screen {
        if let Some(init) = &prop.init {
            if expr_needs_translation(init) {
                hooks.needs_translation = true;
            }
            // Check hook-like initializer calls (`useRouter()`, `useAuth()`, `useNotifications()`,
            // `useVideo(...)`, `useAudio(...)`, `useDialog(...)`)
            if try_hoist_call_hook_prop(prop, init, ctx, hooks) {
                return;
            }
            let val_js = ctx.lower_expr(init);
            hooks
                .derived_lines
                .push(format!("  const {} = {val_js};", crate::expr::js_safe_ident(&prop.name)));
            ctx.local_vars.insert(prop.name.clone());
            ctx.top_level_derived_vars.insert(prop.name.clone());
            ctx.expr_aliases.insert(prop.name.clone(), init.clone());
        } else if prop.getter.is_none() && !prop.is_static {
            // A screen's uninitialized stored property is an input the server supplies with the
            // route (`let newsFeed: [FeedStory]`): read from the screen's props, keyed in
            // snake_case as JSON payloads are (`props.news_feed`). A missing list is empty.
            let key = crate::workspace::camel_to_snake(&prop.name);
            let is_list = prop.type_ann.as_deref().is_some_and(|t| t.trim_start().starts_with('['));
            let val_js =
                if is_list { format!("props.{key} || []") } else { format!("props.{key}") };
            hooks
                .derived_lines
                .push(format!("  const {} = {val_js};", crate::expr::js_safe_ident(&prop.name)));
            ctx.local_vars.insert(prop.name.clone());
            ctx.top_level_derived_vars.insert(prop.name.clone());
        }
    } else {
        if prop.has_attribute("ViewBuilder") && prop.getter.is_none() {
            return;
        }
        // Child `View` struct stored property -> component prop (see `prop_params`).
        let def_js = prop.init.as_ref().map(|def| ctx.lower_expr(def));
        hooks.prop_params.push((
            crate::expr::js_safe_ident(&prop.name),
            prop.name.clone(),
            def_js.filter(|d| d != "null"),
        ));
        ctx.local_vars.insert(prop.name.clone());
        ctx.top_level_derived_vars.insert(prop.name.clone());
    }
}

fn try_hoist_call_hook_prop(
    prop: &PropDecl,
    init: &Expr,
    ctx: &mut ExprLowerContext,
    hooks: &mut ExtractedHooks,
) -> bool {
    let Expr::Call { callee, args, .. } = init else {
        return false;
    };
    let Expr::Ident(fn_name, _) = callee.as_ref() else {
        return false;
    };
    match fn_name.as_str() {
        "useRouter" | "useAuth" | "useNotifications" | "useTheme" | "useWindowDimensions" => {
            hooks
                .hook_lines
                .push(format!("  const {} = {fn_name}();", crate::expr::js_safe_ident(&prop.name)));
            ctx.local_vars.insert(prop.name.clone());
            ctx.top_level_derived_vars.insert(prop.name.clone());
            true
        }
        "useVideo" | "useAudio" | "useDialog" => {
            let arg_js = args
                .first()
                .map(|a| ctx.lower_expr(&a.value))
                .unwrap_or_else(|| format!("'{}'", prop.name));
            hooks.hook_lines.push(format!(
                "  const {} = {fn_name}({arg_js});",
                crate::expr::js_safe_ident(&prop.name)
            ));
            hooks.handle_vars.insert(prop.name.clone(), (fn_name.clone(), arg_js));
            ctx.local_vars.insert(prop.name.clone());
            ctx.top_level_derived_vars.insert(prop.name.clone());
            true
        }
        "useQuery" | "useEntitySet" | "useExperiment" | "useMcpApp" => {
            let lowered_args: Vec<String> = args.iter().map(|a| ctx.lower_expr(&a.value)).collect();
            // Resource hooks return `[rows, status]`; bind the property to the rows.
            let binding = if matches!(fn_name.as_str(), "useQuery" | "useEntitySet") {
                format!("[{}]", prop.name)
            } else {
                prop.name.clone()
            };
            hooks
                .hook_lines
                .push(format!("  const {binding} = {fn_name}({});", lowered_args.join(", ")));
            ctx.local_vars.insert(prop.name.clone());
            ctx.top_level_derived_vars.insert(prop.name.clone());
            true
        }
        _ => false,
    }
}

fn record_prop_type_hints(prop: &PropDecl, target_var: &str, ctx: &mut ExprLowerContext) {
    if let Some(ty) = prop.type_ann.as_deref() {
        let trimmed = ty.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if trimmed.contains(':') {
                ctx.dict_vars.insert(target_var.to_string());
            } else {
                ctx.list_vars.insert(target_var.to_string());
            }
        } else if trimmed.starts_with("Array<") || trimmed.starts_with("Set<") {
            ctx.list_vars.insert(target_var.to_string());
        } else if trimmed.starts_with("Dictionary<") {
            ctx.dict_vars.insert(target_var.to_string());
        } else if matches!(trimmed, "Int" | "Int64" | "Int32" | "Int16" | "Int8" | "UInt") {
            ctx.int_vars.insert(target_var.to_string());
        } else if trimmed == "String" {
            ctx.string_vars.insert(target_var.to_string());
        }
    }
    if let Some(init) = &prop.init {
        if ctx.is_definitely_string(init) {
            ctx.string_vars.insert(target_var.to_string());
        }
        if ctx.is_list_expr(init) {
            ctx.list_vars.insert(target_var.to_string());
        }
        if ctx.is_dict_expr(init) {
            ctx.dict_vars.insert(target_var.to_string());
        }
        if ctx.is_int_expr(init) {
            ctx.int_vars.insert(target_var.to_string());
        }
    }
}

fn default_init_for_type(type_ann: Option<&str>) -> String {
    match type_ann.map(str::trim) {
        Some("Int" | "Int64" | "Int32" | "Double" | "Float" | "CGFloat") => "0".to_string(),
        Some("Bool") => "false".to_string(),
        Some("String") => "''".to_string(),
        Some(t) if t.starts_with('[') && t.contains(':') => "{}".to_string(),
        Some(t) if t.starts_with('[') => "[]".to_string(),
        Some(t) if t.ends_with('?') => "null".to_string(),
        _ => "null".to_string(),
    }
}

/// Walks `@ViewBuilder` statements to extract `.onAppear`, `.onDisappear`, `.onChange`, `.task`,
/// `AetherTool(...)`, `GeometryReader`, and `String(localized:)` usage.
pub fn extract_hooks_and_effects_from_stmts(
    stmts: &[Stmt],
    ctx: &mut ExprLowerContext,
    hooks: &mut ExtractedHooks,
    top_level: bool,
) {
    for stmt in stmts {
        if stmt_needs_translation(stmt) {
            hooks.needs_translation = true;
        }
        match stmt {
            Stmt::Prop(prop) => {
                if let Some(init) = &prop.init {
                    if top_level && try_hoist_call_hook_prop(prop, init, ctx, hooks) {
                        continue;
                    }
                    if top_level && !prop.is_var && !prop.destructured_names.is_empty() {
                        // `let (a, b) = pair` -> `const [a, b] = pair;`
                        let val_js = ctx.lower_expr(init);
                        hooks.derived_lines.push(format!(
                            "  const [{}] = {val_js};",
                            prop.destructured_names.join(", ")
                        ));
                        for dn in &prop.destructured_names {
                            ctx.aliases.remove(dn);
                            ctx.local_vars.insert(dn.clone());
                            ctx.top_level_derived_vars.insert(dn.clone());
                        }
                        continue;
                    }
                    if top_level && !prop.is_var {
                        let val_js = ctx.lower_expr(init);
                        hooks.derived_lines.push(format!(
                            "  const {} = {val_js};",
                            crate::expr::js_safe_ident(&prop.name)
                        ));
                        ctx.local_vars.insert(prop.name.clone());
                        ctx.top_level_derived_vars.insert(prop.name.clone());
                        ctx.expr_aliases.insert(prop.name.clone(), init.clone());
                        record_prop_type_hints(prop, &prop.name, ctx);
                    }
                }
            }
            Stmt::LocalFunc(f) => {
                if f.is_view_builder() {
                    ctx.view_helpers
                        .insert(f.name.clone(), crate::expr::ViewHelperDecl::Func(f.clone()));
                } else {
                    ctx.helper_funcs.insert(f.name.clone(), f.clone());
                }
            }
            Stmt::If { then_branch, else_branch, .. } => {
                extract_hooks_and_effects_from_stmts(then_branch, ctx, hooks, false);
                extract_hooks_and_effects_from_stmts(else_branch, ctx, hooks, false);
            }
            Stmt::Switch { cases, .. } => {
                for c in cases {
                    extract_hooks_and_effects_from_stmts(&c.body, ctx, hooks, false);
                }
            }
            Stmt::Expr(expr) | Stmt::Return { value: Some(expr), .. } => {
                extract_effects_from_view_expr(expr, ctx, hooks);
            }
            _ => {}
        }
    }
}

fn extract_effects_from_view_expr(
    expr: &Expr,
    ctx: &mut ExprLowerContext,
    hooks: &mut ExtractedHooks,
) {
    if let Expr::Call { callee, args, trailing_closure, additional_trailing_closures, .. } = expr {
        // Standalone `AetherTool(...)` / `useTool(...)`
        if let Expr::Ident(name, _) = callee.as_ref() {
            if matches!(name.as_str(), "AetherTool" | "useTool") {
                let mut merged_args = args.clone();
                if let Some(tc) = trailing_closure {
                    merged_args.push(CallArg {
                        label: Some("execute".to_string()),
                        value: Expr::Closure((**tc).clone()),
                        span: tc.span,
                    });
                }
                let call = lower_use_tool_call(&merged_args, ctx, hooks);
                hooks.hook_lines.push(format!("  {call};"));
                return;
            }
            if name == "GeometryReader" {
                hooks.needs_window_dims = true;
            }
        }

        // Postfix lifecycle modifiers (`.onAppear`, `.onDisappear`, `.onChange`, `.task`)
        if let Expr::Member { target, name, .. } = callee.as_ref() {
            extract_effects_from_view_expr(target, ctx, hooks);
            match name.as_str() {
                "onAppear" => {
                    if let Some(tc) = trailing_closure.as_deref().or_else(|| {
                        args.first().and_then(|a| match &a.value {
                            Expr::Closure(c) => Some(c),
                            _ => None,
                        })
                    }) {
                        let body = take_web_page_loads(&tc.body, hooks);
                        if body.is_empty() {
                            return;
                        }
                        let stmts_js = lower_action_stmt_block_with_mode(&body, ctx, hooks, true);
                        hooks.effect_lines.push(format!(
                            "  useEffect(() => {{ {}; }}, []);",
                            stmts_js.join("; ")
                        ));
                    }
                    return;
                }
                "onDisappear" => {
                    if let Some(tc) = trailing_closure.as_deref() {
                        let stmts_js =
                            lower_action_stmt_block_with_mode(&tc.body, ctx, hooks, true);
                        hooks.effect_lines.push(format!(
                            "  useEffect(() => {{ return () => {{ {}; }}; }}, []);",
                            stmts_js.join("; ")
                        ));
                    }
                    return;
                }
                "onChange" => {
                    if let Some(of_expr) = find_arg(args, "of", Some(0)) {
                        let dep_js = ctx.lower_expr(of_expr);
                        let tc_opt = trailing_closure.as_deref().or_else(|| {
                            args.iter().find_map(|a| match &a.value {
                                Expr::Closure(c) if a.label.as_deref() != Some("of") => Some(c),
                                _ => None,
                            })
                        });
                        let initial =
                            matches!(find_arg(args, "initial", None), Some(Expr::BoolLit(true, _)));
                        if let Some(tc) = tc_opt {
                            // SwiftUI's `onChange` does not fire on first render (unless
                            // `initial: true`) and exposes the previous value, so shadow the
                            // dependency in state and compare before running the body.
                            let id = hooks.effect_lines.len();
                            let prev = format!("ocPrev{id}");
                            let set_prev = format!("setOcPrev{id}");
                            let mut inner_ctx = ctx.clone();
                            // Bind 1-arg `{ newVal in }` or 2-arg `{ oldVal, newVal in }`.
                            if tc.params.len() == 1 {
                                if let ClosureParam::Single { name: p, .. } = &tc.params[0] {
                                    inner_ctx.local_vars.remove(p);
                                    inner_ctx.aliases.insert(p.clone(), dep_js.clone());
                                }
                            } else if tc.params.len() >= 2 {
                                if let ClosureParam::Single { name: p_old, .. } = &tc.params[0] {
                                    if p_old != "_" {
                                        inner_ctx.local_vars.remove(p_old);
                                        inner_ctx.aliases.insert(p_old.clone(), prev.clone());
                                    }
                                }
                                if let ClosureParam::Single { name: p_new, .. } = &tc.params[1] {
                                    inner_ctx.local_vars.remove(p_new);
                                    inner_ctx.aliases.insert(p_new.clone(), dep_js.clone());
                                }
                            }
                            let stmts_js = lower_action_stmt_block_with_mode(
                                &tc.body, &inner_ctx, hooks, false,
                            );
                            hooks.effect_lines.push(format!(
                                "  const [{prev}, {set_prev}] = useState({dep_js});"
                            ));
                            let guard = if initial {
                                String::new()
                            } else {
                                format!("if ({prev} === {dep_js}) return; ")
                            };
                            hooks.effect_lines.push(format!(
                                "  useEffect(() => {{ {guard}{set_prev}({dep_js}); {}; }}, [{dep_js}]);",
                                stmts_js.join("; ")
                            ));
                        }
                    }
                    return;
                }
                "task" => {
                    let dep_opt = find_arg(args, "id", None).map(|e| ctx.lower_expr(e));
                    if let Some(tc) = trailing_closure.as_deref() {
                        let body = take_web_page_loads(&tc.body, hooks);
                        if body.is_empty() {
                            return;
                        }
                        let tc = ClosureExpr { body, ..tc.clone() };
                        let eff =
                            lower_task_closure_to_use_effect(&tc, dep_opt.as_deref(), ctx, hooks);
                        hooks.effect_lines.push(format!("  {eff}"));
                    }
                    return;
                }
                "sensoryFeedback" => {
                    if let Some(trig_expr) = find_arg(args, "trigger", Some(1)) {
                        let dep_js = ctx.lower_expr(trig_expr);
                        let style = args
                            .first()
                            .and_then(|a| lower_sensory_feedback_style(&a.value))
                            .unwrap_or("light");
                        let id = hooks.effect_lines.len();
                        let prev = format!("ocPrev{id}");
                        let set_prev = format!("setOcPrev{id}");
                        hooks
                            .effect_lines
                            .push(format!("  const [{prev}, {set_prev}] = useState({dep_js});"));
                        hooks.effect_lines.push(format!(
                            "  useEffect(() => {{ if ({prev} === {dep_js}) return; {set_prev}({dep_js}); Aether.haptic({}); }}, [{dep_js}]);",
                            crate::expr::quote_js_string(style)
                        ));
                    }
                    return;
                }
                _ => {}
            }
        }

        if let Some(tc) = trailing_closure {
            extract_hooks_and_effects_from_stmts(&tc.body, ctx, hooks, false);
        }
        for (_, add_tc) in additional_trailing_closures {
            extract_hooks_and_effects_from_stmts(&add_tc.body, ctx, hooks, false);
        }
    }
}

/// Records the `page.load(...)` calls on `WebPage` handles in `stmts` (`ExtractedHooks::web_pages`)
/// and returns the remaining statements: the load is the `WebView`'s content, not an effect.
fn take_web_page_loads(stmts: &[Stmt], hooks: &mut ExtractedHooks) -> Vec<Stmt> {
    if hooks.web_pages.is_empty() {
        return stmts.to_vec();
    }
    let mut rest = Vec::new();
    for st in stmts {
        if let Some((page, src)) = web_page_load_of(st, hooks) {
            hooks.web_pages.insert(page, src);
        } else {
            rest.push(st.clone());
        }
    }
    rest
}

fn web_page_load_of(st: &Stmt, hooks: &ExtractedHooks) -> Option<(String, WebPageSource)> {
    let Stmt::Expr(expr) = st else {
        return None;
    };
    // `page.load(...)`, or `try? await page.load(...)` in a `.task`.
    let mut e = expr;
    while let Expr::Try { expr: inner, .. } | Expr::Await { expr: inner, .. } = e {
        e = inner;
    }
    let Expr::Call { callee, args, .. } = e else {
        return None;
    };
    let Expr::Member { target, name, .. } = callee.as_ref() else {
        return None;
    };
    let Expr::Ident(page, _) = target.as_ref() else {
        return None;
    };
    if name != "load" || !hooks.web_pages.contains_key(page) {
        return None;
    }
    if let Some(html) = find_arg(args, "html", None) {
        return Some((page.clone(), WebPageSource::Html(html.clone())));
    }
    let first = args.iter().find(|a| a.label.is_none())?;
    let url = match &first.value {
        Expr::Call { callee, args: req_args, .. } if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "URLRequest") => {
            find_arg(req_args, "url", Some(0))?.clone()
        }
        other => other.clone(),
    };
    Some((page.clone(), WebPageSource::Url(url)))
}

fn lower_task_closure_to_use_effect(
    tc: &ClosureExpr,
    dep_js: Option<&str>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> String {
    let deps_str = match dep_js {
        Some(d) => format!("[{d}]"),
        None => "[]".to_string(),
    };

    // Detect `while !Task.isCancelled { try? await Task.sleep(...) ... }` repeating timer loop!
    if tc.body.len() == 1 {
        if let Stmt::While { body: loop_body, .. } = &tc.body[0] {
            if let Some((delay_ms, rest_stmts)) = split_leading_task_sleep(loop_body) {
                let body_js = lower_action_stmt_block_with_mode(rest_stmts, ctx, hooks, true);
                return format!(
                    "useEffect(() => {{ const __timer = setInterval(() => {{ {}; }}, {delay_ms}); return () => clearInterval(__timer); }}, {deps_str});",
                    body_js.join("; ")
                );
            }
        }
    }

    // Detect one-shot `try? await Task.sleep(...)` followed by statements!
    if let Some((delay_ms, rest_stmts)) = split_leading_task_sleep(&tc.body) {
        let body_js = lower_action_stmt_block_with_mode(rest_stmts, ctx, hooks, true);
        return format!(
            "useEffect(() => {{ const __timer = setTimeout(() => {{ {}; }}, {delay_ms}); return () => clearTimeout(__timer); }}, {deps_str});",
            body_js.join("; ")
        );
    }

    let body_js = lower_action_stmt_block_with_mode(&tc.body, ctx, hooks, true);
    format!("useEffect(() => {{ {}; }}, {deps_str});", body_js.join("; "))
}

fn split_leading_task_sleep(stmts: &[Stmt]) -> Option<(i64, &[Stmt])> {
    let first = stmts.first()?;
    let Stmt::Expr(expr) = first else {
        return None;
    };
    let ms = extract_task_sleep_ms(expr)?;
    Some((ms, &stmts[1..]))
}

pub(crate) fn extract_task_sleep_ms(expr: &Expr) -> Option<i64> {
    match expr {
        Expr::Try { expr: inner, .. } | Expr::Await { expr: inner, .. } => {
            extract_task_sleep_ms(inner)
        }
        Expr::Call { callee, args, .. } => {
            let Expr::Member { target, name, .. } = callee.as_ref() else {
                return None;
            };
            if !matches!(target.as_ref(), Expr::Ident(t, _) if t == "Task") || name != "sleep" {
                return None;
            }
            if let Some(ns_expr) = find_arg(args, "nanoseconds", Some(0)) {
                if let Some(ns) = eval_const_float(ns_expr) {
                    return Some((ns / 1_000_000.0).round() as i64);
                }
            }
            if let Some(for_expr) = find_arg(args, "for", None) {
                if let Expr::Call { callee: dur_callee, args: dur_args, .. } = for_expr {
                    let unit = match dur_callee.as_ref() {
                        Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => name.as_str(),
                        _ => "",
                    };
                    if let Some(v) = dur_args.first().and_then(|a| eval_const_float(&a.value)) {
                        return match unit {
                            "milliseconds" => Some(v.round() as i64),
                            "seconds" => Some((v * 1000.0).round() as i64),
                            "microseconds" => Some((v / 1000.0).round() as i64),
                            "nanoseconds" => Some((v / 1_000_000.0).round() as i64),
                            _ => Some(500),
                        };
                    }
                }
            }
            Some(500)
        }
        _ => None,
    }
}

fn lower_use_tool_call(args: &[CallArg], ctx: &ExprLowerContext, hooks: &ExtractedHooks) -> String {
    let mut entries = Vec::new();
    for (idx, arg) in args.iter().enumerate() {
        let key = arg.label.as_deref().unwrap_or(match idx {
            0 => "name",
            1 => "description",
            _ => "",
        });
        if key.is_empty() {
            continue;
        }
        if key == "execute" {
            let handler =
                crate::lower::actions::lower_action_handler(&arg.value, "execute", ctx, hooks);
            entries.push(format!("execute: {handler}"));
        } else {
            entries.push(format!("{key}: {}", ctx.lower_expr(&arg.value)));
        }
    }
    format!("useTool({{{}}})", entries.join(", "))
}

pub fn stmt_needs_translation(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Prop(p) => p.init.as_ref().is_some_and(expr_needs_translation),
        Stmt::Assign { target, value, .. } => {
            expr_needs_translation(target) || expr_needs_translation(value)
        }
        Stmt::If { conditions, then_branch, else_branch, .. } => {
            conditions.iter().any(|c| match c {
                ConditionItem::Bool(e)
                | ConditionItem::Let { value: Some(e), .. }
                | ConditionItem::Case { value: e, .. } => expr_needs_translation(e),
                _ => false,
            }) || then_branch.iter().any(stmt_needs_translation)
                || else_branch.iter().any(stmt_needs_translation)
        }
        Stmt::Switch { subject, cases, .. } => {
            expr_needs_translation(subject)
                || cases.iter().any(|c| c.body.iter().any(stmt_needs_translation))
        }
        Stmt::Return { value: Some(e), .. } | Stmt::Expr(e) => expr_needs_translation(e),
        _ => false,
    }
}

fn collect_nav_path_vars_from_stmts(stmts: &[Stmt], hooks: &mut ExtractedHooks) {
    for stmt in stmts {
        match stmt {
            Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => {
                collect_nav_path_vars_from_expr(e, hooks);
            }
            Stmt::If { then_branch, else_branch, .. } => {
                collect_nav_path_vars_from_stmts(then_branch, hooks);
                collect_nav_path_vars_from_stmts(else_branch, hooks);
            }
            Stmt::Switch { cases, .. } => {
                for c in cases {
                    collect_nav_path_vars_from_stmts(&c.body, hooks);
                }
            }
            _ => {}
        }
    }
}

fn collect_nav_path_vars_from_expr(expr: &Expr, hooks: &mut ExtractedHooks) {
    if let Expr::Call { callee, args, trailing_closure, additional_trailing_closures, .. } = expr {
        if let Expr::Ident(name, _) = callee.as_ref() {
            if matches!(name.as_str(), "NavigationStack" | "NavigationView") {
                if let Some(path_arg) = find_arg(args, "path", Some(0)) {
                    let target = match path_arg {
                        Expr::Binding { target, .. } => target.as_ref(),
                        other => other,
                    };
                    if let Expr::Ident(var_name, _) = target {
                        hooks
                            .nav_path_vars
                            .entry(var_name.clone())
                            .or_insert_with(|| "/home".to_string());
                    }
                }
            }
        }
        if let Expr::Member { target, .. } = callee.as_ref() {
            collect_nav_path_vars_from_expr(target, hooks);
        }
        if let Some(tc) = trailing_closure {
            collect_nav_path_vars_from_stmts(&tc.body, hooks);
        }
        for (_, add_tc) in additional_trailing_closures {
            collect_nav_path_vars_from_stmts(&add_tc.body, hooks);
        }
    }
}

fn collect_focus_vars_from_stmts(stmts: &[Stmt], hooks: &mut ExtractedHooks) {
    for stmt in stmts {
        match stmt {
            Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => {
                collect_focus_vars_from_expr(e, hooks);
            }
            Stmt::If { then_branch, else_branch, .. } => {
                collect_focus_vars_from_stmts(then_branch, hooks);
                collect_focus_vars_from_stmts(else_branch, hooks);
            }
            Stmt::Switch { cases, .. } => {
                for c in cases {
                    collect_focus_vars_from_stmts(&c.body, hooks);
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn focus_equals_key(expr: &Expr) -> Option<String> {
    match expr {
        Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => Some(name.clone()),
        Expr::StringLit(s, _) => Some(s.clone()),
        Expr::IntLit(n, _) => Some(n.to_string()),
        _ => None,
    }
}

fn lower_sensory_feedback_style(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => Some(match name.as_str() {
            "impact" => "medium",
            other => other,
        }),
        Expr::Call { callee, args, .. } => {
            if matches!(
                callee.as_ref(),
                Expr::LeadingDot { name, .. } | Expr::Member { name, .. } if name == "impact"
            ) {
                if let Some(w_expr) = find_arg(args, "weight", Some(0))
                    .or_else(|| find_arg(args, "flexibility", None))
                {
                    if let Expr::LeadingDot { name, .. } | Expr::Member { name, .. } = w_expr {
                        return Some(name.as_str());
                    }
                }
                return Some("medium");
            }
            None
        }
        _ => None,
    }
}

fn collect_focus_vars_from_expr(expr: &Expr, hooks: &mut ExtractedHooks) {
    let (_, steps) = crate::lower::modifiers::split_view_and_modifiers(expr);
    if !steps.is_empty() {
        let mut focus_var = None;
        let mut focus_eq = None;
        let mut explicit_id = None;
        for step in &steps {
            if step.name == "focused" {
                if let Some(arg) = step.args.first() {
                    let target = match &arg.value {
                        Expr::Binding { target, .. } => target.as_ref(),
                        other => other,
                    };
                    if let Expr::Ident(v, _) = target {
                        focus_var = Some(v.clone());
                    }
                }
                if let Some(eq_arg) = step.args.get(1) {
                    focus_eq = focus_equals_key(&eq_arg.value);
                }
            } else if matches!(step.name, "id" | "accessibilityIdentifier") {
                if let Some(Expr::StringLit(id_s, _)) = step.args.first().map(|a| &a.value) {
                    explicit_id = Some(id_s.clone());
                }
            }
        }
        if let Some(fvar) = focus_var {
            if let Some(eq_key) = focus_eq {
                if let Some(id) = explicit_id {
                    hooks.focus_value_vars.insert((fvar.clone(), eq_key), id.clone());
                    hooks.focus_vars.entry(fvar).or_insert(id);
                } else {
                    let def_id = format!("focus_{fvar}_{eq_key}");
                    hooks
                        .focus_value_vars
                        .entry((fvar.clone(), eq_key))
                        .or_insert_with(|| def_id.clone());
                    hooks.focus_vars.entry(fvar).or_insert(def_id);
                }
            } else if let Some(id) = explicit_id {
                hooks.focus_vars.insert(fvar, id);
            } else {
                hooks.focus_vars.entry(fvar.clone()).or_insert_with(|| format!("focus_{fvar}"));
            }
        }
    }
    if let Expr::Call { callee, args, trailing_closure, additional_trailing_closures, .. } = expr {
        if let Expr::Member { target, .. } = callee.as_ref() {
            collect_focus_vars_from_expr(target, hooks);
        }
        for arg in args {
            collect_focus_vars_from_expr(&arg.value, hooks);
        }
        if let Some(tc) = trailing_closure {
            collect_focus_vars_from_stmts(&tc.body, hooks);
        }
        for (_, add_tc) in additional_trailing_closures {
            collect_focus_vars_from_stmts(&add_tc.body, hooks);
        }
    }
}

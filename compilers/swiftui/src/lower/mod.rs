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

//! Top-level SwiftUI-to-TSX route lowering orchestrator (`lower_swift_to_tsx`).
//! Coordinates `state_hooks`, `modifiers`, `views`, `components`, `repeaters`,
//! `actions`, `vector_canvas`, `tables`, `native_views`, and `SwiftWorkspace`.

pub mod actions;
pub mod code_scanner;
pub mod collapsing_header;
pub mod components;
pub mod gestures;
pub mod modifiers;
pub mod motion;
pub mod native_views;
pub mod repeaters;
pub mod scroll_link;
pub mod scroll_transition;
pub mod state_hooks;
pub mod styles;
pub mod tables;
pub mod vector_canvas;
pub mod views;

use crate::ast::{Attribute, ConditionItem, Expr, FuncDecl, Stmt, StructDecl, SwiftFile, TopDecl};
use crate::expr::{quote_js_string, EnumModelInfo, ExprLowerContext, ViewHelperDecl};
use crate::lower::actions::lower_action_stmt_block_with_mode;
use crate::lower::components::lower_stmt_list_to_jsx;
use crate::lower::state_hooks::{
    extract_hooks_and_effects_from_stmts, extract_hooks_from_view_struct, ExtractedHooks,
};
use crate::lower::styles::find_arg;
use crate::workspace::SwiftWorkspace;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// Output of lowering a `.swift` route file into canonical TSX for `aether_compiler`.
#[derive(Clone, Debug)]
pub struct LoweredTsx {
    pub tsx_source: String,
    pub virtual_tsx_path: PathBuf,
    pub virtual_files: HashMap<PathBuf, String>,
    pub module_sources: std::collections::BTreeMap<String, (PathBuf, String)>,
    pub known_mcp_app_uris: BTreeSet<String>,
    pub screen_untrusted: bool,
}

/// Lowers a parsed and validated [`SwiftFile`] AST into a [`LoweredTsx`] bundle
/// purely from the Swift AST and imported `.swift` workspace modules.
pub fn lower_swift_to_tsx(file: &SwiftFile, entry_path: &Path, ws: &SwiftWorkspace) -> LoweredTsx {
    let mut virtual_files = HashMap::new();
    let virtual_tsx_path = entry_path.with_extension("tsx");
    let virtual_dir = virtual_tsx_path.parent().unwrap_or_else(|| Path::new(""));
    let entry_dir = entry_path.parent().unwrap_or_else(|| Path::new(""));

    for (mod_key, mod_ast) in &ws.modules {
        let mod_tsx = emit_tsx_from_swift_ast(mod_ast, ws, false);
        let rel_tsx_path = Path::new(mod_key).with_extension("tsx");
        virtual_files.insert(virtual_dir.join(&rel_tsx_path), mod_tsx.clone());
        virtual_files.insert(entry_dir.join(&rel_tsx_path), mod_tsx);
    }

    let tsx_source = emit_tsx_from_swift_ast(file, ws, true);
    virtual_files.insert(virtual_tsx_path.clone(), tsx_source.clone());

    let (screen_attr, _, _) = locate_entry_view(file);
    let screen_untrusted = screen_attr
        .and_then(|attr| find_arg(&attr.args, "trusted", None))
        .is_some_and(|e| matches!(e, Expr::BoolLit(false, _)));

    LoweredTsx {
        tsx_source,
        virtual_tsx_path,
        virtual_files,
        module_sources: ws.module_sources.clone(),
        known_mcp_app_uris: ws.known_mcp_app_uris.clone(),
        screen_untrusted,
    }
}

enum EntryTarget<'a> {
    ViewStruct(&'a StructDecl),
    ViewFunc(&'a FuncDecl),
}

fn locate_entry_view(
    file: &SwiftFile,
) -> (Option<&Attribute>, Option<&str>, Option<EntryTarget<'_>>) {
    let mut screen_attr =
        file.file_attributes.iter().find(|a| a.name == "Screen" || a.name.ends_with(".Screen"));

    // 1. Explicit `@Screen` struct or `@ViewBuilder func`
    for decl in &file.declarations {
        match decl {
            TopDecl::Struct(s) if s.is_view() => {
                if let Some(attr) = s.screen_attribute() {
                    return (Some(attr), Some(s.name.as_str()), Some(EntryTarget::ViewStruct(s)));
                }
            }
            TopDecl::Func(f) if f.is_view_builder() => {
                if let Some(attr) = f.screen_attribute() {
                    return (Some(attr), Some(f.name.as_str()), Some(EntryTarget::ViewFunc(f)));
                }
            }
            _ => {}
        }
    }

    // 2. Prefer the `EvalComponent` / `Component` contract names, then the composition root
    let mut view_structs: Vec<&StructDecl> = Vec::new();
    for decl in &file.declarations {
        if let TopDecl::Struct(s) = decl {
            if s.is_view() {
                view_structs.push(s);
            }
        }
    }

    if let Some(eval_s) = view_structs.iter().find(|s| s.name == "EvalComponent") {
        return (screen_attr, Some(eval_s.name.as_str()), Some(EntryTarget::ViewStruct(eval_s)));
    }

    // `Component` is the entry name the eval and app prompts ask for.
    if let Some(s) = view_structs.iter().find(|s| s.name == "Component") {
        return (screen_attr, Some(s.name.as_str()), Some(EntryTarget::ViewStruct(s)));
    }

    // Otherwise the root of the composition graph: the zero-required-prop `View` that no
    // other view in the file uses. Helper views (cards, rows, headers) are used by the
    // screen, so neither their position in the file nor their names decide.
    let candidates: Vec<&StructDecl> =
        view_structs.iter().copied().filter(|s| !has_required_component_props(s)).collect();
    let roots: Vec<&StructDecl> = candidates
        .iter()
        .copied()
        .filter(|s| {
            !view_structs.iter().any(|o| o.name != s.name && struct_references_ident(o, &s.name))
        })
        .collect();
    if let [root] = roots.as_slice() {
        return (screen_attr, Some(root.name.as_str()), Some(EntryTarget::ViewStruct(root)));
    }

    // Ambiguous: prefer the last unused zero-required-prop view, then the last one.
    if let Some(zero_prop_last) = roots.last().or_else(|| candidates.last()) {
        return (
            screen_attr,
            Some(zero_prop_last.name.as_str()),
            Some(EntryTarget::ViewStruct(zero_prop_last)),
        );
    }

    if let Some(last_s) = view_structs.last() {
        return (screen_attr, Some(last_s.name.as_str()), Some(EntryTarget::ViewStruct(last_s)));
    }

    for decl in &file.declarations {
        if let TopDecl::Func(f) = decl {
            if f.is_view_builder() {
                if let Some(a) = f.screen_attribute() {
                    screen_attr = Some(a);
                }
                return (screen_attr, Some(f.name.as_str()), Some(EntryTarget::ViewFunc(f)));
            }
        }
    }

    (screen_attr, None, None)
}

fn has_required_component_props(s: &StructDecl) -> bool {
    s.properties.iter().any(|p| {
        p.name != "body"
            && p.getter.is_none()
            && p.init.is_none()
            && !p.has_attribute("State")
            && !p.has_attribute("StateObject")
            && !p.has_attribute("AppStorage")
            && !p.has_attribute("SceneStorage")
            && !p.has_attribute("Environment")
            && !p.has_attribute("AetherQuery")
            && !p.has_attribute("Query")
            && !p.has_attribute("AetherEntity")
            && !p.has_attribute("AetherEntitySet")
            && !p.has_attribute("AetherExperiment")
            && !p.has_attribute("AetherTool")
            && !p.has_attribute("AetherMcpApp")
    })
}

/// Emits a complete canonical Aether JSX (`.tsx`) module from a parsed [`SwiftFile`] AST.
pub fn emit_tsx_from_swift_ast(file: &SwiftFile, ws: &SwiftWorkspace, is_entry: bool) -> String {
    let mut base_ctx = build_base_expr_context(file, ws);
    let mut out = String::new();

    let local_view_names: Vec<String> = file
        .declarations
        .iter()
        .filter_map(|d| match d {
            TopDecl::Struct(s) if s.is_view() => Some(s.name.clone()),
            TopDecl::Func(f) if f.is_view_builder() => Some(f.name.clone()),
            _ => None,
        })
        .collect();

    // 1. Workspace component & native view imports + stylesheet
    let mut mod_to_syms: std::collections::BTreeMap<&str, Vec<&str>> =
        std::collections::BTreeMap::new();
    for (comp_name, mod_key) in &ws.symbol_to_module {
        if !local_view_names.contains(comp_name) {
            mod_to_syms.entry(mod_key.as_str()).or_default().push(comp_name.as_str());
        }
    }
    for (mod_key, syms) in mod_to_syms {
        out.push_str(&format!("import {{ {} }} from './{mod_key}';\n", syms.join(", ")));
    }
    if file_references_ident(file, "CameraView") {
        out.push_str("import {CameraView} from 'expo-camera';\n");
    }
    for pkg in aether_native_view_registry::builtin_packages() {
        let referenced = file_references_ident(file, pkg.component())
            || pkg.aliases("swiftui").any(|alias| file_references_ident(file, alias));
        if referenced {
            out.push_str(&format!("import {{{}}} from '{}';\n", pkg.component(), pkg.name()));
        }
    }
    if is_entry {
        if let Some(sheet) = &ws.stylesheet_rel_path {
            out.push_str(&format!("import '{sheet}';\n"));
        }
    }
    if !out.is_empty() {
        out.push('\n');
    }

    // 2. Locate entry `View` struct / `@ViewBuilder func`
    let (screen_attr, entry_name_opt, entry_target) = locate_entry_view(file);

    // 3. Emit `@Screen(...)` metadata export if present
    if let Some(attr) = screen_attr {
        if let Some(Expr::StringLit(t, _)) = find_arg(&attr.args, "title", Some(0)) {
            base_ctx.screen_title = Some(t.clone());
        }
        if !attr.args.is_empty() {
            let mut fields = Vec::new();
            for (idx, arg) in attr.args.iter().enumerate() {
                let key =
                    arg.label.as_deref().unwrap_or(if idx == 0 { "title" } else { "description" });
                let val_js = base_ctx.lower_expr(&arg.value);
                fields.push(format!("{key}: {val_js}"));
            }
            out.push_str(&format!("export const metadata = {{ {} }};\n\n", fields.join(", ")));
        }
    }

    // 4. Emit `@McpApp(...)` metadata export if present
    if let Some(mcp_attr) = locate_mcp_app_attribute(file) {
        let mut fields = Vec::new();
        for (idx, arg) in mcp_attr.args.iter().enumerate() {
            let key = arg.label.as_deref().unwrap_or(if idx == 0 { "uri" } else { "" });
            if !key.is_empty() {
                fields.push(format!("{key}: {}", base_ctx.lower_expr(&arg.value)));
            }
        }
        out.push_str(&format!("export const mcpApp = {{ {} }};\n\n", fields.join(", ")));
    }

    // 5. Emit top-level `let` constants
    for decl in &file.declarations {
        if let TopDecl::Prop(prop) = decl {
            if let Some(init) = &prop.init {
                let val_js = base_ctx.lower_expr(init);
                if prop.name == "mcpApp" {
                    out.push_str(&format!("export const mcpApp = {val_js};\n\n"));
                } else {
                    out.push_str(&format!(
                        "const {} = {val_js};\n\n",
                        crate::expr::js_safe_ident(&prop.name)
                    ));
                }
                base_ctx.local_vars.insert(prop.name.clone());
                if base_ctx.is_list_expr(init) {
                    base_ctx.list_vars.insert(prop.name.clone());
                }
            }
        }
    }

    // 6. Emit non-entry custom `struct SubView: View` components in this file!
    let is_standalone_component_module = !is_entry
        || entry_target.as_ref().is_some_and(|et| match et {
            EntryTarget::ViewStruct(s) => screen_attr.is_none() && has_required_component_props(s),
            EntryTarget::ViewFunc(f) => screen_attr.is_none() && !f.params.is_empty(),
        });

    if is_standalone_component_module {
        let mut emitted_default = false;
        for decl in &file.declarations {
            match decl {
                TopDecl::Struct(s) if s.is_view() => {
                    let comp_tsx = lower_view_struct_tsx(s, &base_ctx, false, false, false, true);
                    out.push_str(&comp_tsx);
                    out.push_str("\n\n");
                    if !emitted_default {
                        out.push_str(&format!("export default {};\n", s.name));
                        emitted_default = true;
                    }
                }
                TopDecl::Func(f) if f.is_view_builder() => {
                    let comp_tsx = lower_view_func_tsx(f, &base_ctx, false, true);
                    out.push_str(&comp_tsx);
                    out.push_str("\n\n");
                    if !emitted_default {
                        out.push_str(&format!("export default {};\n", f.name));
                        emitted_default = true;
                    }
                }
                _ => {}
            }
        }
        return out;
    }

    // Entry screen file: emit helper `struct SubView: View` components first, then `export default
    // function <Entry>`!
    for decl in &file.declarations {
        if let TopDecl::Struct(s) = decl {
            if s.is_view() && Some(s.name.as_str()) != entry_name_opt {
                let called_in_hstack = file_calls_component_in_hstack(file, &s.name);
                let sub_tsx =
                    lower_view_struct_tsx(s, &base_ctx, false, called_in_hstack, false, false);
                out.push_str(&sub_tsx);
                out.push_str("\n\n");
                if sub_tsx.contains("width: '100%'")
                    || (called_in_hstack && sub_tsx.contains("flex: 1"))
                {
                    base_ctx.full_width_components.insert(s.name.clone());
                }
            }
        }
    }

    if let Some(et) = entry_target {
        let wrap_in_main = screen_attr.is_some();
        match et {
            EntryTarget::ViewStruct(s) => {
                out.push_str(&lower_view_struct_tsx(s, &base_ctx, true, false, wrap_in_main, true));
                out.push('\n');
            }
            EntryTarget::ViewFunc(f) => {
                base_ctx.view_helpers.remove(&f.name);
                out.push_str(&lower_view_func_tsx(f, &base_ctx, wrap_in_main, true));
                out.push('\n');
            }
        }
    }

    out
}

fn lower_view_struct_tsx(
    view: &StructDecl,
    base_ctx: &ExprLowerContext,
    is_entry_screen: bool,
    called_in_hstack: bool,
    wrap_in_main: bool,
    export_symbol: bool,
) -> String {
    let mut ctx = base_ctx.clone();
    ctx.self_type = Some(view.name.clone());
    ctx.code_scanner_sheets = code_scanner::collect_sheets(view, &ctx.data_scanner_wrappers);
    ctx.with_animation_states = crate::lower::motion::with_animation_states(view, &ctx);
    let mut hooks = ExtractedHooks::default();
    extract_hooks_from_view_struct(view, is_entry_screen, &mut ctx, &mut hooks);

    let jsx_indent = if wrap_in_main { 6 } else { 4 };
    let body_stmts = view.body_property().and_then(|b| b.getter.as_deref()).unwrap_or(&[]);
    let jsx_lines = crate::lower::components::lower_stmt_list_to_jsx_with_parent(
        body_stmts,
        called_in_hstack,
        &ctx,
        &hooks,
        jsx_indent,
    );

    format_component_fn_tsx(
        &view.name,
        is_entry_screen,
        export_symbol,
        wrap_in_main,
        &ctx,
        &hooks,
        jsx_lines,
    )
}

fn file_calls_component_in_hstack(file: &SwiftFile, comp_name: &str) -> bool {
    file.declarations.iter().any(|d| match d {
        TopDecl::Struct(s) => {
            s.properties.iter().any(|p| {
                p.getter
                    .as_ref()
                    .is_some_and(|g| stmts_call_component_in_hstack(g, comp_name, false))
            }) || s
                .methods
                .iter()
                .any(|m| stmts_call_component_in_hstack(&m.body, comp_name, false))
        }
        TopDecl::Func(f) => stmts_call_component_in_hstack(&f.body, comp_name, false),
        _ => false,
    })
}

fn stmts_call_component_in_hstack(stmts: &[Stmt], comp_name: &str, in_hstack: bool) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => {
            expr_calls_component_in_hstack(e, comp_name, in_hstack)
        }
        Stmt::If { then_branch, else_branch, .. } => {
            stmts_call_component_in_hstack(then_branch, comp_name, in_hstack)
                || stmts_call_component_in_hstack(else_branch, comp_name, in_hstack)
        }
        Stmt::Switch { cases, .. } => {
            cases.iter().any(|c| stmts_call_component_in_hstack(&c.body, comp_name, in_hstack))
        }
        _ => false,
    })
}

fn expr_calls_component_in_hstack(expr: &Expr, comp_name: &str, in_hstack: bool) -> bool {
    let (base, _) = crate::lower::modifiers::split_view_and_modifiers(expr);
    match base {
        Expr::Call { callee, args, trailing_closure, additional_trailing_closures, .. } => {
            let fn_name = match callee.as_ref() {
                Expr::Ident(n, _) => n.as_str(),
                _ => "",
            };
            if fn_name == comp_name && in_hstack {
                return true;
            }
            let next_in_hstack = match fn_name {
                "HStack" | "LazyHStack" | "GridRow" => true,
                "VStack" | "LazyVStack" | "ZStack" | "List" | "Form" | "Section" => false,
                _ => in_hstack,
            };
            args.iter().any(|a| expr_calls_component_in_hstack(&a.value, comp_name, next_in_hstack))
                || trailing_closure.as_ref().is_some_and(|tc| {
                    stmts_call_component_in_hstack(&tc.body, comp_name, next_in_hstack)
                })
                || additional_trailing_closures.iter().any(|(_, c)| {
                    stmts_call_component_in_hstack(&c.body, comp_name, next_in_hstack)
                })
        }
        Expr::Ternary { then_expr, else_expr, .. } => {
            expr_calls_component_in_hstack(then_expr, comp_name, in_hstack)
                || expr_calls_component_in_hstack(else_expr, comp_name, in_hstack)
        }
        _ => false,
    }
}

fn lower_view_func_tsx(
    func: &FuncDecl,
    base_ctx: &ExprLowerContext,
    wrap_in_main: bool,
    export_symbol: bool,
) -> String {
    let mut ctx = base_ctx.clone();
    let mut hooks = ExtractedHooks::default();
    let is_entry = func.params.is_empty();
    for p in &func.params {
        if let Some(def) = &p.default_value {
            let d_js = ctx.lower_expr(def);
            hooks.derived_lines.push(format!(
                "  const {} = props.{} ?? {d_js};",
                crate::expr::js_safe_ident(&p.name),
                p.name
            ));
        } else {
            hooks.derived_lines.push(format!(
                "  const {} = props.{};",
                crate::expr::js_safe_ident(&p.name),
                p.name
            ));
        }
        ctx.local_vars.insert(p.name.clone());
        ctx.top_level_derived_vars.insert(p.name.clone());
    }
    extract_hooks_and_effects_from_stmts(&func.body, &mut ctx, &mut hooks, true);
    let jsx_indent = if wrap_in_main { 6 } else { 4 };
    let jsx_lines = lower_stmt_list_to_jsx(&func.body, &ctx, &hooks, jsx_indent);

    format_component_fn_tsx(
        &func.name,
        is_entry,
        export_symbol,
        wrap_in_main,
        &ctx,
        &hooks,
        jsx_lines,
    )
}

fn format_component_fn_tsx(
    fn_name: &str,
    is_default_export: bool,
    export_symbol: bool,
    wrap_in_main: bool,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    jsx_lines: Vec<String>,
) -> String {
    let mut lines = Vec::new();
    let mut jsx_lines = jsx_lines;
    // Child components take their stored properties as a destructured parameter, like a
    // hand-written TSX component, so call-site literals bind statically (a `prevPath ? ... :
    // null` folds away) and `@Binding` callbacks can be inlined without `props.`.
    let destructure = !hooks.prop_params.is_empty();
    let params_sig = if destructure {
        let mut parts: Vec<String> = hooks
            .prop_params
            .iter()
            .map(|(js, name, def)| {
                let bind = if js == name { js.clone() } else { format!("{name}: {js}") };
                match def {
                    Some(d) => format!("{bind} = {d}"),
                    None => bind,
                }
            })
            .collect();
        if jsx_lines.iter().any(|l| l.contains("props.children")) {
            parts.push("children".to_string());
            for l in jsx_lines.iter_mut() {
                *l = l.replace("props.children", "children");
            }
        }
        format!("{{{}}}: any", parts.join(", "))
    } else {
        "props: any".to_string()
    };
    let header = if is_default_export && export_symbol {
        format!("export default function {fn_name}({params_sig}) {{")
    } else if export_symbol {
        format!("export function {fn_name}({params_sig}) {{")
    } else {
        format!("function {fn_name}({params_sig}) {{")
    };
    lines.push(header);
    if !destructure {
        for (js, name, def) in &hooks.prop_params {
            match def {
                Some(d) => lines.push(format!("  const {js} = props.{name} ?? {d};")),
                None => lines.push(format!("  const {js} = props.{name};")),
            }
        }
    }
    // A component with props names itself on its root element (`component_name`), as the TSX
    // corpus does, so inspectors and parity tooling can attribute its subtree.
    if !is_default_export && !hooks.prop_params.is_empty() {
        inject_component_name_on_first_element(&mut jsx_lines, fn_name);
    }

    if hooks.needs_translation {
        lines.push("  const {t, i18n} = useTranslation();".to_string());
    }
    let needs_win_dims = hooks.needs_window_dims
        || hooks
            .derived_lines
            .iter()
            .chain(jsx_lines.iter())
            .any(|l| l.contains("__ae_viewportWidth") || l.contains("__ae_viewportHeight"));
    if needs_win_dims {
        lines.push(
            "  const {width: __ae_viewportWidth, height: __ae_viewportHeight} = useWindowDimensions();"
                .to_string(),
        );
    }

    let (pre_hook_helpers, post_hook_helpers) = emit_referenced_js_helpers(ctx, hooks, &jsx_lines);
    lines.extend(pre_hook_helpers);
    lines.extend(hooks.hook_lines.clone());
    lines.extend(hooks.derived_lines.clone());
    lines.extend(post_hook_helpers);
    lines.extend(hooks.effect_lines.clone());

    lines.push("  return (".to_string());
    if wrap_in_main {
        lines.push("    <main>".to_string());
        lines.extend(jsx_lines);
        lines.push("    </main>".to_string());
    } else if jsx_lines.is_empty() {
        lines.push("    <div />".to_string());
    } else if jsx_lines.first().is_some_and(|l| l.trim_start().starts_with('{')) {
        lines.push("    <div>".to_string());
        lines.extend(jsx_lines);
        lines.push("    </div>".to_string());
    } else {
        lines.extend(jsx_lines);
    }
    lines.push("  );".to_string());
    lines.push("}".to_string());
    lines.join("\n")
}

fn emit_referenced_js_helpers(
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    jsx_lines: &[String],
) -> (Vec<String>, Vec<String>) {
    let mut pre_hooks = Vec::new();
    let mut post_hooks = Vec::new();
    if ctx.helper_funcs.is_empty() {
        return (pre_hooks, post_hooks);
    }

    let hook_code = hooks.hook_lines.join("\n");
    let combined_code = hooks
        .hook_lines
        .iter()
        .chain(hooks.derived_lines.iter())
        .chain(hooks.effect_lines.iter())
        .chain(jsx_lines.iter())
        .cloned()
        .collect::<Vec<_>>()
        .join("\n");

    let mut needed: BTreeSet<String> = BTreeSet::new();
    let mut needed_in_hooks: BTreeSet<String> = BTreeSet::new();
    let mut queue: Vec<String> = Vec::new();
    for fn_name in ctx.helper_funcs.keys() {
        let call_pat = format!("{fn_name}(");
        if combined_code.contains(&call_pat) {
            needed.insert(fn_name.clone());
            queue.push(fn_name.clone());
            if hook_code.contains(&call_pat) {
                needed_in_hooks.insert(fn_name.clone());
            }
        }
    }

    while let Some(cur_name) = queue.pop() {
        if let Some(f) = ctx.helper_funcs.get(&cur_name) {
            let cur_js = lower_js_helper_func(f, ctx, hooks);
            let cur_in_hooks = needed_in_hooks.contains(&cur_name);
            for other_name in ctx.helper_funcs.keys() {
                let call_pat = format!("{other_name}(");
                if cur_js.contains(&call_pat) || stmts_reference_ident(&f.body, other_name) {
                    if cur_in_hooks {
                        needed_in_hooks.insert(other_name.clone());
                    }
                    if !needed.contains(other_name) {
                        needed.insert(other_name.clone());
                        queue.push(other_name.clone());
                    }
                }
            }
        }
    }

    for fn_name in needed {
        if let Some(f) = ctx.helper_funcs.get(&fn_name) {
            let lowered = lower_js_helper_func(f, ctx, hooks);
            if f.is_static || needed_in_hooks.contains(&fn_name) {
                pre_hooks.push(lowered);
            } else {
                post_hooks.push(lowered);
            }
        }
    }
    (pre_hooks, post_hooks)
}

fn lower_js_helper_func(func: &FuncDecl, ctx: &ExprLowerContext, hooks: &ExtractedHooks) -> String {
    let mut fn_ctx = ctx.clone();
    let mut param_sigs = Vec::new();
    for p in &func.params {
        fn_ctx.aliases.remove(&p.name);
        fn_ctx.local_vars.insert(p.name.clone());
        if matches!(p.type_ann.as_deref(), Some("Int" | "Int64" | "Int32")) {
            fn_ctx.int_vars.insert(p.name.clone());
        }
        if let Some(def) = &p.default_value {
            param_sigs.push(format!("{}: any = {}", p.name, ctx.lower_expr(def)));
        } else {
            param_sigs.push(format!("{}: any", p.name));
        }
    }

    let mut body_stmts = lower_action_stmt_block_with_mode(&func.body, &fn_ctx, hooks, false);
    if func.return_type.as_deref().is_some_and(|rt| rt != "Void" && rt != "()")
        && !body_stmts.is_empty()
    {
        if let Some(last) = body_stmts.last_mut() {
            let trimmed = last.trim_start();
            if !trimmed.starts_with("return")
                && !trimmed.starts_with("if ")
                && !trimmed.starts_with("for ")
                && !trimmed.starts_with("while ")
                && !trimmed.starts_with("switch ")
                && !trimmed.starts_with("try ")
            {
                *last = format!("return {last}");
            }
        }
    }

    format!(
        "  function {}({}) {{ {}; }}",
        crate::expr::js_safe_ident(&func.name),
        param_sigs.join(", "),
        body_stmts.join("; ")
    )
}

fn build_base_expr_context(file: &SwiftFile, ws: &SwiftWorkspace) -> ExprLowerContext {
    let mut ctx = ExprLowerContext::new();
    ctx.css_modifier_classes = ws.css_modifier_classes.clone();
    ctx.view_extensions = ws.view_extensions.clone();
    ctx.icons_config = ws.icons_config.clone();

    for mod_ast in ws.modules.values() {
        populate_file_decls_into_ctx(mod_ast, &mut ctx, false);
    }
    populate_file_decls_into_ctx(file, &mut ctx, true);
    for mod_ast in ws.modules.values() {
        ctx.data_scanner_wrappers
            .extend(code_scanner::collect_data_scanner_wrappers(&mod_ast.declarations));
    }
    ctx.data_scanner_wrappers
        .extend(code_scanner::collect_data_scanner_wrappers(&file.declarations));
    ctx
}

fn populate_file_decls_into_ctx(
    file: &SwiftFile,
    ctx: &mut ExprLowerContext,
    is_current_file: bool,
) {
    for decl in &file.declarations {
        populate_single_top_decl(decl, ctx, is_current_file);
    }
}

fn register_nested_static_aliases(outer_prefix: &str, decl: &TopDecl, ctx: &mut ExprLowerContext) {
    match decl {
        TopDecl::Struct(ns) => {
            let qual_type = format!("{outer_prefix}.{}", ns.name);
            for p in ns.properties.iter().filter(|p| p.is_static) {
                if let Some(init) = &p.init {
                    let v = ctx.lower_expr(init);
                    ctx.aliases.insert(format!("{qual_type}.{}", p.name), v);
                    ctx.expr_aliases.insert(format!("{qual_type}.{}", p.name), init.clone());
                }
            }
            for nested in &ns.nested_types {
                register_nested_static_aliases(&qual_type, nested, ctx);
            }
        }
        TopDecl::Enum(ne) => {
            let qual_type = format!("{outer_prefix}.{}", ne.name);
            for p in ne.properties.iter().filter(|p| p.is_static) {
                if let Some(init) = &p.init {
                    let v = ctx.lower_expr(init);
                    ctx.aliases.insert(format!("{qual_type}.{}", p.name), v);
                    ctx.expr_aliases.insert(format!("{qual_type}.{}", p.name), init.clone());
                }
            }
            for nested in &ne.nested_types {
                register_nested_static_aliases(&qual_type, nested, ctx);
            }
        }
        _ => {}
    }
}

fn populate_single_top_decl(decl: &TopDecl, ctx: &mut ExprLowerContext, is_current_file: bool) {
    match decl {
        TopDecl::Struct(s) => {
            for nested in &s.nested_types {
                populate_single_top_decl(nested, ctx, is_current_file);
                register_nested_static_aliases(&s.name, nested, ctx);
            }
            if s.is_view() {
                // Record component parameter metadata (`(internal_name, external_label,
                // is_binding)`)
                let mut params = Vec::new();
                // `static let` constants are not instance props; expose `ViewName.prop` as the
                // folded initializer so sibling views can reference it too.
                for p in s.properties.iter().filter(|p| p.is_static) {
                    if let Some(init) = &p.init {
                        let v = ctx.lower_expr(init);
                        ctx.aliases.insert(format!("{}.{}", s.name, p.name), v);
                        ctx.expr_aliases.insert(format!("{}.{}", s.name, p.name), init.clone());
                    }
                }
                // Check explicit `init(...)` if defined!
                let mut action_params = Vec::new();
                if let Some(init_fn) = s.methods.iter().find(|m| m.is_init) {
                    for p in &init_fn.params {
                        let is_b = p.type_ann.as_deref().is_some_and(|t| t.starts_with("Binding<"));
                        params.push((p.name.clone(), p.external_label.clone(), is_b));
                        if p.type_ann.as_deref().is_some_and(|t| t.contains("->"))
                            && !matches!(p.name.as_str(), "content" | "label")
                        {
                            action_params.push(p.name.clone());
                        }
                    }
                } else {
                    for p in &s.properties {
                        if p.name == "body"
                            || p.is_static
                            || p.getter.is_some()
                            || p.has_attribute("State")
                            || p.has_attribute("StateObject")
                            || p.has_attribute("AppStorage")
                            || p.has_attribute("SceneStorage")
                            || p.has_attribute("Environment")
                            || p.has_attribute("AetherQuery")
                            || p.has_attribute("Query")
                            || p.has_attribute("AetherEntity")
                            || p.has_attribute("AetherEntitySet")
                            || p.has_attribute("AetherExperiment")
                            || p.has_attribute("AetherTool")
                            || p.has_attribute("AetherMcpApp")
                        {
                            continue;
                        }
                        params.push((p.name.clone(), None, p.has_attribute("Binding")));
                        if p.type_ann.as_deref().is_some_and(|t| t.contains("->"))
                            && !p.has_attribute("ViewBuilder")
                            && !matches!(p.name.as_str(), "content" | "label")
                        {
                            action_params.push(p.name.clone());
                        }
                    }
                }
                if !action_params.is_empty() {
                    ctx.component_action_params.insert(s.name.clone(), action_params);
                }
                ctx.component_params.insert(s.name.clone(), params);
            } else if s.is_shape() {
                ctx.shape_structs.insert(s.name.clone(), s.clone());
            } else {
                // Value-type model `struct TodoItem { let id: Int; var title: String; var done =
                // false }`
                let mut fields = Vec::new();
                let mut field_names = Vec::new();
                for p in &s.properties {
                    if p.is_static {
                        if let Some(init) = &p.init {
                            let v = ctx.lower_expr(init);
                            ctx.aliases.insert(format!("{}.{}", s.name, p.name), v);
                            ctx.expr_aliases.insert(format!("{}.{}", s.name, p.name), init.clone());
                        }
                        continue;
                    }
                    if let Some(getter) = &p.getter {
                        ctx.model_getters
                            .insert(p.name.clone(), (field_names.clone(), getter.clone()));
                        continue;
                    }
                    let def_js = p.init.as_ref().map(|e| ctx.lower_expr(e));
                    if p.type_ann.as_deref() == Some("String")
                        || p.init.as_ref().is_some_and(|e| ctx.is_definitely_string(e))
                    {
                        ctx.struct_string_fields.insert(p.name.clone());
                    } else {
                        ctx.struct_non_string_fields.insert(p.name.clone());
                    }
                    fields.push((p.name.clone(), def_js));
                    field_names.push(p.name.clone());
                }
                // Update `model_getters` with full `field_names` in case computed getter appeared
                // earlier
                for p in &s.properties {
                    if let Some(getter) = &p.getter {
                        ctx.model_getters
                            .insert(p.name.clone(), (field_names.clone(), getter.clone()));
                    }
                }
                for m in &s.methods {
                    if m.is_static {
                        ctx.helper_funcs.insert(format!("{}_{}", s.name, m.name), m.clone());
                    } else if !m.is_init {
                        ctx.model_methods.insert(m.name.clone(), (field_names.clone(), m.clone()));
                    }
                }
                ctx.struct_models.insert(s.name.clone(), fields);
            }
        }
        TopDecl::Enum(e) => {
            for nested in &e.nested_types {
                populate_single_top_decl(nested, ctx, is_current_file);
                register_nested_static_aliases(&e.name, nested, ctx);
            }
            let mut cases = Vec::new();
            for c in &e.cases {
                let val_js = match &c.raw_value {
                    Some(rv) => ctx.lower_expr(rv),
                    None => quote_js_string(&c.name),
                };
                ctx.leading_dot_cases.entry(c.name.clone()).or_insert_with(|| val_js.clone());
                cases.push((c.name.clone(), val_js));
            }
            for p in &e.properties {
                if p.is_static {
                    if let Some(init) = &p.init {
                        let v = ctx.lower_expr(init);
                        ctx.aliases.insert(format!("{}.{}", e.name, p.name), v);
                        ctx.expr_aliases.insert(format!("{}.{}", e.name, p.name), init.clone());
                    }
                    continue;
                }
                if let Some(getter) = &p.getter {
                    if p.name != "id" {
                        if let (
                            Some((_, existing_stmts)),
                            [Stmt::Switch { cases: new_cases, .. }],
                        ) = (ctx.model_getters.get_mut(&p.name), getter.as_slice())
                        {
                            if let [Stmt::Switch { cases: existing_cases, .. }] =
                                existing_stmts.as_mut_slice()
                            {
                                let non_default: Vec<_> =
                                    new_cases.iter().filter(|c| !c.is_default).cloned().collect();
                                let insert_pos = existing_cases
                                    .iter()
                                    .position(|c| c.is_default)
                                    .unwrap_or(existing_cases.len());
                                existing_cases.splice(insert_pos..insert_pos, non_default);
                                continue;
                            }
                        }
                        ctx.model_getters.insert(p.name.clone(), (Vec::new(), getter.clone()));
                    }
                }
            }
            ctx.enum_models.insert(e.name.clone(), EnumModelInfo { cases });
        }
        TopDecl::Func(f) => {
            if f.is_view_builder() {
                let params: Vec<(String, Option<String>, bool)> = f
                    .params
                    .iter()
                    .map(|p| (p.name.clone(), p.external_label.clone(), false))
                    .collect();
                ctx.component_params.insert(f.name.clone(), params);
                if is_current_file {
                    ctx.view_helpers.insert(f.name.clone(), ViewHelperDecl::Func(f.clone()));
                }
            } else if is_current_file {
                ctx.helper_funcs.insert(f.name.clone(), f.clone());
            }
        }
        TopDecl::Prop(p) => {
            if let Some(init) = &p.init {
                ctx.expr_aliases.insert(p.name.clone(), init.clone());
                if ctx.is_list_expr(init) {
                    ctx.list_vars.insert(p.name.clone());
                }
            }
        }
        TopDecl::Extension(ext) => {
            if matches!(ext.target_type.as_str(), "View" | "SwiftUI.View") {
                for m in &ext.methods {
                    ctx.view_extensions.insert(m.name.clone(), m.clone());
                }
            }
        }
        TopDecl::TypeAlias(_) => {}
    }
}

fn locate_mcp_app_attribute(file: &SwiftFile) -> Option<&Attribute> {
    let is_mcp = |a: &Attribute| {
        matches!(a.name.as_str(), "McpApp" | "McpAppMeta")
            || a.name.ends_with(".McpApp")
            || a.name.ends_with(".McpAppMeta")
    };
    if let Some(a) = file.file_attributes.iter().find(|a| is_mcp(a)) {
        return Some(a);
    }
    for decl in &file.declarations {
        match decl {
            TopDecl::Struct(s) => {
                if let Some(a) = s.attributes.iter().find(|a| is_mcp(a)) {
                    return Some(a);
                }
            }
            TopDecl::Func(f) => {
                if let Some(a) = f.attributes.iter().find(|a| is_mcp(a)) {
                    return Some(a);
                }
            }
            _ => {}
        }
    }
    None
}

/// Whether any property initializer, getter, or method of `s` references `target`.
fn struct_references_ident(s: &StructDecl, target: &str) -> bool {
    s.properties.iter().any(|p| {
        p.init.as_ref().is_some_and(|e| expr_references_ident(e, target))
            || p.getter.as_ref().is_some_and(|g| stmts_reference_ident(g, target))
    }) || s.methods.iter().any(|m| stmts_reference_ident(&m.body, target))
}

pub(crate) fn file_references_ident(file: &SwiftFile, target: &str) -> bool {
    file.declarations.iter().any(|d| match d {
        TopDecl::Struct(s) => struct_references_ident(s, target),
        TopDecl::Func(f) => stmts_reference_ident(&f.body, target),
        TopDecl::Prop(p) => p.init.as_ref().is_some_and(|e| expr_references_ident(e, target)),
        _ => false,
    })
}

pub fn stmts_reference_ident(stmts: &[Stmt], target: &str) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Prop(p) => {
            p.init.as_ref().is_some_and(|e| expr_references_ident(e, target))
                || p.getter.as_ref().is_some_and(|g| stmts_reference_ident(g, target))
        }
        Stmt::LocalFunc(f) => stmts_reference_ident(&f.body, target),
        Stmt::Assign { target: t, value, .. } => {
            expr_references_ident(t, target) || expr_references_ident(value, target)
        }
        Stmt::If { conditions, then_branch, else_branch, .. } => {
            conditions.iter().any(|c| match c {
                ConditionItem::Bool(e)
                | ConditionItem::Let { value: Some(e), .. }
                | ConditionItem::Case { value: e, .. } => expr_references_ident(e, target),
                _ => false,
            }) || stmts_reference_ident(then_branch, target)
                || stmts_reference_ident(else_branch, target)
        }
        Stmt::Guard { conditions, else_branch, .. } => {
            conditions.iter().any(|c| match c {
                ConditionItem::Bool(e)
                | ConditionItem::Let { value: Some(e), .. }
                | ConditionItem::Case { value: e, .. } => expr_references_ident(e, target),
                _ => false,
            }) || stmts_reference_ident(else_branch, target)
        }
        Stmt::Switch { subject, cases, .. } => {
            expr_references_ident(subject, target)
                || cases.iter().any(|c| stmts_reference_ident(&c.body, target))
        }
        Stmt::For { iterable, body, .. } => {
            expr_references_ident(iterable, target) || stmts_reference_ident(body, target)
        }
        Stmt::While { body, .. } | Stmt::RepeatWhile { body, .. } | Stmt::Defer { body, .. } => {
            stmts_reference_ident(body, target)
        }
        Stmt::DoCatch { do_body, catch_clauses, .. } => {
            stmts_reference_ident(do_body, target)
                || catch_clauses.iter().any(|(_, cb)| stmts_reference_ident(cb, target))
        }
        Stmt::Return { value: Some(e), .. } | Stmt::Expr(e) => expr_references_ident(e, target),
        _ => false,
    })
}

pub fn expr_references_ident(expr: &Expr, target: &str) -> bool {
    match expr {
        Expr::Ident(id, _) => id == target,
        Expr::StringTemplate(parts, _) => parts.iter().any(|p| match p {
            crate::ast::StringPart::Interpolation(sub) => expr_references_ident(sub, target),
            crate::ast::StringPart::Literal(_) => false,
        }),
        Expr::ArrayLit(items, _) => items.iter().any(|e| expr_references_ident(e, target)),
        Expr::DictLit(pairs, _) => pairs
            .iter()
            .any(|(k, v)| expr_references_ident(k, target) || expr_references_ident(v, target)),
        Expr::Tuple(elems, _) => elems.iter().any(|(_, e)| expr_references_ident(e, target)),
        Expr::Binding { target: t, .. }
        | Expr::Unary { expr: t, .. }
        | Expr::IsType { expr: t, .. }
        | Expr::TypeCast { expr: t, .. }
        | Expr::Try { expr: t, .. }
        | Expr::Await { expr: t, .. } => expr_references_ident(t, target),
        // `self.name` reads the property `name`.
        Expr::Member { target: t, name, .. } if matches!(t.as_ref(), Expr::SelfRef(_)) => {
            name == target
        }
        Expr::Member { target: t, .. } => expr_references_ident(t, target),
        Expr::Subscript { target: t, args, .. } => {
            expr_references_ident(t, target)
                || args.iter().any(|a| expr_references_ident(&a.value, target))
        }
        Expr::Binary { left, right, .. } => {
            expr_references_ident(left, target) || expr_references_ident(right, target)
        }
        Expr::Ternary { cond, then_expr, else_expr, .. } => {
            expr_references_ident(cond, target)
                || expr_references_ident(then_expr, target)
                || expr_references_ident(else_expr, target)
        }
        Expr::Call { callee, args, trailing_closure, additional_trailing_closures, .. } => {
            expr_references_ident(callee, target)
                || args.iter().any(|a| expr_references_ident(&a.value, target))
                || trailing_closure
                    .as_ref()
                    .is_some_and(|tc| stmts_reference_ident(&tc.body, target))
                || additional_trailing_closures
                    .iter()
                    .any(|(_, c)| stmts_reference_ident(&c.body, target))
        }
        Expr::Closure(c) => stmts_reference_ident(&c.body, target),
        Expr::IfExpr { then_branch, else_branch, .. } => {
            stmts_reference_ident(then_branch, target) || stmts_reference_ident(else_branch, target)
        }
        Expr::SwitchExpr { subject, cases, .. } => {
            expr_references_ident(subject, target)
                || cases.iter().any(|c| stmts_reference_ident(&c.body, target))
        }
        _ => false,
    }
}

/// Adds `component_name="<name>"` to the first JSX element in `lines` (unless already set).
fn inject_component_name_on_first_element(lines: &mut [String], comp_name: &str) {
    for line in lines.iter_mut() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('<') && !trimmed.starts_with("</") && !trimmed.starts_with("<>") {
            if trimmed.contains("component_name=") {
                return;
            }
            let indent_len = line.len() - trimmed.len();
            let after_lt = &trimmed[1..];
            let tag_len = after_lt
                .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
                .unwrap_or(after_lt.len());
            line.insert_str(indent_len + 1 + tag_len, &format!(" component_name=\"{comp_name}\""));
            return;
        }
    }
}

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

//! Top-level Kotlin/Compose-to-TSX route lowering orchestrator (`lower_compose_to_tsx`).
//! Coordinates `state_hooks`, `modifiers`, `actions`, `composables`, `repeaters`,
//! `vector_canvas`, `native_views`, `components`, and `ComposeWorkspace`.

pub mod actions;
pub mod code_scanner;
pub mod collapsing_header;
pub mod components;
pub mod composables;
pub mod gestures;
pub mod modifiers;
pub mod motion;
pub mod native_views;
pub mod repeaters;
pub mod scroll_link;
pub mod state_hooks;
pub mod styles;
pub mod vector_canvas;

use crate::ast::{Annotation, Expr, FunDecl, KotlinFile, Stmt, TopDecl};
use crate::expr::ExprLowerContext;
use crate::lower::components::{lower_helper_composable_decl, lower_stmt_list_to_jsx};
use crate::lower::state_hooks::{extract_hooks_from_stmts, ExtractedHooks};
use crate::workspace::ComposeWorkspace;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Output of lowering a `.kt` route file into canonical TSX for `aether_compiler`.
#[derive(Clone, Debug)]
pub struct LoweredTsx {
    pub tsx_source: String,
    pub virtual_tsx_path: PathBuf,
    pub virtual_files: HashMap<PathBuf, String>,
    pub module_sources: std::collections::BTreeMap<String, (PathBuf, String)>,
    pub known_mcp_app_uris: std::collections::BTreeSet<String>,
    pub screen_untrusted: bool,
}

/// Lowers a parsed and validated [`KotlinFile`] AST into a [`LoweredTsx`] bundle
/// purely from the Kotlin AST and imported `.kt` workspace modules.
pub fn lower_compose_to_tsx(
    file: &KotlinFile,
    entry_path: &Path,
    ws: &ComposeWorkspace,
) -> LoweredTsx {
    let mut virtual_files = HashMap::new();
    let virtual_tsx_path = compute_virtual_tsx_path(entry_path);
    let virtual_dir = virtual_tsx_path.parent().unwrap_or_else(|| Path::new(""));
    let entry_dir = entry_path.parent().unwrap_or_else(|| Path::new(""));

    // Lower any imported `.kt` workspace helper/component modules into virtual `.tsx` files
    for (mod_key, mod_ast) in &ws.modules {
        let mod_tsx = emit_tsx_from_kotlin_ast(mod_ast, ws, false);
        let rel_tsx_path = Path::new(mod_key).with_extension("tsx");
        virtual_files.insert(virtual_dir.join(&rel_tsx_path), mod_tsx.clone());
        virtual_files.insert(entry_dir.join(&rel_tsx_path), mod_tsx);
    }

    let tsx_source = emit_tsx_from_kotlin_ast(file, ws, true);
    virtual_files.insert(virtual_tsx_path.clone(), tsx_source.clone());

    let (screen_ann, _, _) = locate_screen_and_handlers(file);
    let screen_untrusted = screen_ann
        .and_then(|ann| crate::lower::styles::find_arg(&ann.args, "trusted", None))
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

/// Computes the canonical virtual `.tsx` path for a `.kt` route without touching disk.
///
/// The virtual file sits next to the `.kt` source (`src/compose/hub.kt` ->
/// `src/compose/hub.tsx`), so the screen id the backend derives from it is the
/// route the `.kt` file is served at (`/compose/hub`), and relative navigation
/// targets (`navigate("01_lesson")`) canonicalize to `/compose/01_lesson`.
fn compute_virtual_tsx_path(entry_path: &Path) -> PathBuf {
    let parent = entry_path.parent().unwrap_or_else(|| Path::new(""));
    let stem = entry_path.file_stem().and_then(|s| s.to_str()).unwrap_or("screen");
    parent.join(format!("{stem}.tsx"))
}

/// Generates a complete Aether JSX (`.tsx`) module directly from a parsed [`KotlinFile`] AST.
pub fn emit_tsx_from_kotlin_ast(
    file: &KotlinFile,
    ws: &ComposeWorkspace,
    is_entry: bool,
) -> String {
    let mut base_ctx = build_base_expr_context(file, ws);
    let mut out = String::new();

    // 1. Imports for workspace components and stylesheet
    let local_fn_names: Vec<String> = file
        .declarations
        .iter()
        .filter_map(|d| match d {
            TopDecl::Fun(f) => Some(f.name.clone()),
            _ => None,
        })
        .collect();

    for (comp_name, mod_key) in &ws.symbol_to_module {
        if !local_fn_names.contains(comp_name) {
            out.push_str(&format!("import {{ {comp_name} }} from './{mod_key}';\n"));
        }
    }

    // Emit native view package imports when referenced in the file
    for pkg in aether_native_view_registry::builtin_packages() {
        if file_references_ident(file, pkg.component()) {
            out.push_str(&format!("import {{ {} }} from '{}';\n", pkg.component(), pkg.name()));
        }
    }

    if is_entry {
        if let Some(sheet) = &ws.stylesheet_rel_path {
            out.push_str(&format!("import '{sheet}';\n"));
        }
    }

    // 2. Locate `@Screen` entry declaration (function or class)
    let (screen_ann, screen_name, entry_fn) = locate_screen_and_handlers(file);
    let entry_fn_name = entry_fn.map(|f| f.name.as_str());
    let has_main_entry = entry_fn
        .is_some_and(|ef| screen_ann.is_some() || (is_entry && ef.params.is_empty()))
        || !file.top_statements.is_empty();
    if let Some(ef) = entry_fn {
        base_ctx.composable_helpers.remove(ef.name.as_str());
        if let Some(overloads) = base_ctx.composable_overloads.get_mut(ef.name.as_str()) {
            overloads.retain(|f| f.params.len() != ef.params.len());
        }
    }

    // 4. Emit `@Screen(...)` metadata export if arguments are present
    if let Some(ann) = screen_ann {
        if !ann.args.is_empty() {
            let mut fields = Vec::new();
            for (idx, arg) in ann.args.iter().enumerate() {
                let key =
                    arg.name.as_deref().unwrap_or(if idx == 0 { "title" } else { "description" });
                let val_js = base_ctx.lower_expr(&arg.value);
                fields.push(format!("{key}: {val_js}"));
            }
            out.push_str(&format!("export const metadata = {{ {} }};\n\n", fields.join(", ")));
        }
    }

    // 4b. Emit `@McpApp(...)` / `@McpAppMeta(...)` producer metadata export if present
    if let Some(mcp_ann) = locate_mcp_app_annotation(file) {
        let mcp_js = lower_mcp_app_annotation(mcp_ann, &base_ctx);
        out.push_str(&format!("export const mcpApp = {mcp_js};\n\n"));
    }

    // 5. Emit top-level `val` properties (`DEFAULT_TODOS`, `mcpApp`, etc.)
    for decl in &file.declarations {
        if let TopDecl::Property(prop) = decl {
            if let Some(init) = &prop.init {
                let val_js = lower_mcp_app_value_expr(init, &base_ctx);
                if prop.name == "mcpApp" {
                    out.push_str(&format!("export const mcpApp = {val_js};\n\n"));
                } else {
                    out.push_str(&format!("const {} = {val_js};\n\n", prop.name));
                }
                base_ctx.local_vars.insert(prop.name.clone());
                if base_ctx.is_list_expr(init) {
                    base_ctx.list_vars.insert(prop.name.clone());
                }
            }
        }
    }

    // 6. Emit standalone/workspace `@Composable` component functions when there is no main
    //    `@Screen` entry (same-file `@Composable` helpers inside a `@Screen` entry are inlined at
    //    call sites).
    if !has_main_entry {
        let mut emitted_default = false;
        for decl in &file.declarations {
            if let TopDecl::Fun(f) = decl {
                if f.receiver_type.as_deref() == Some("Modifier") || !f.is_composable() {
                    continue;
                }
                if is_entry && entry_fn_name.is_some() && entry_fn_name != Some(f.name.as_str()) {
                    continue;
                }
                let export_helper = true;
                let helper_tsx = lower_helper_composable_decl(f, &base_ctx, export_helper);
                out.push_str(&helper_tsx);
                out.push_str("\n\n");
                if !emitted_default {
                    out.push_str(&format!("export default {};\n", f.name));
                    emitted_default = true;
                }
            }
        }
    }

    // 7. Emit main `@Screen` or standalone entry `@Composable`
    if let Some(ef) = entry_fn {
        if screen_ann.is_some() || (is_entry && ef.params.is_empty()) {
            let fn_ident = screen_name.unwrap_or(ef.name.as_str());
            let entry_tsx = lower_screen_entry_fn(fn_ident, ef, &base_ctx, screen_ann.is_some());
            out.push_str(&entry_tsx);
            out.push('\n');
        }
    } else if !file.top_statements.is_empty() {
        // Script-style `.kts` top statements
        let dummy_fn = FunDecl {
            annotations: Vec::new(),
            receiver_type: None,
            name: "ScriptScreen".to_string(),
            params: Vec::new(),
            return_type: None,
            body: file.top_statements.clone(),
            expr_body: None,
            span: crate::diag::Span::default(),
        };
        let entry_tsx = lower_screen_entry_fn("ScriptScreen", &dummy_fn, &base_ctx, true);
        out.push_str(&entry_tsx);
        out.push('\n');
    }

    out
}

fn build_base_expr_context(file: &KotlinFile, ws: &ComposeWorkspace) -> ExprLowerContext {
    let mut ctx = ExprLowerContext::new();
    ctx.css_modifier_classes = ws.css_modifier_classes.clone();
    ctx.modifier_extensions = ws.modifier_extensions.clone();
    ctx.icons_config = ws.icons_config.clone();

    // Populate from workspace modules first
    for mod_ast in ws.modules.values() {
        populate_file_decls_into_ctx(mod_ast, &mut ctx, false);
    }
    populate_file_decls_into_ctx(file, &mut ctx, true);
    ctx
}

fn populate_file_decls_into_ctx(
    file: &KotlinFile,
    ctx: &mut ExprLowerContext,
    is_current_file: bool,
) {
    for decl in &file.declarations {
        match decl {
            TopDecl::Fun(f) => {
                if f.receiver_type.as_deref() == Some("Modifier") {
                    ctx.modifier_extensions.insert(f.name.clone(), f.clone());
                } else if f.is_composable() {
                    let param_names: Vec<String> =
                        f.params.iter().map(|p| p.name.clone()).collect();
                    ctx.component_param_names.insert(f.name.clone(), param_names);
                    if is_current_file {
                        ctx.composable_helpers.insert(f.name.clone(), f.clone());
                        ctx.composable_overloads.entry(f.name.clone()).or_default().push(f.clone());
                    }
                } else if f.receiver_type.is_none() {
                    ctx.helper_funs.insert(f.name.clone(), f.clone());
                }
            }
            TopDecl::Property(p) => {
                if let Some(init) = &p.init {
                    if ctx.is_list_expr(init) {
                        ctx.list_vars.insert(p.name.clone());
                    }
                    ctx.expr_aliases.insert(p.name.clone(), init.clone());
                    if let Expr::Call { callee, args, .. } = init {
                        if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Regex") {
                            if let Some(first) = args.first() {
                                if let Expr::StringLit(pat, _) = &first.value {
                                    ctx.regex_vars.insert(p.name.clone(), pat.clone());
                                }
                            }
                        }
                    }
                }
            }
            TopDecl::Class(cls) => {
                if cls.is_data {
                    let mut specs = Vec::new();
                    for param in &cls.primary_params {
                        let def_s = param.default_value.as_ref().map(|e| ctx.lower_expr(e));
                        specs.push((param.name.clone(), def_s));
                    }
                    ctx.data_classes.insert(cls.name.clone(), specs);
                }
                if cls.is_enum {
                    let mut entry_lits = Vec::new();
                    let mut entry_call_args = Vec::new();
                    for entry in &cls.enum_entries {
                        let lower_entry = entry.to_ascii_lowercase();
                        let quoted = crate::expr::quote_js_string(&lower_entry);
                        ctx.aliases.insert(format!("{}.{entry}", cls.name), quoted.clone());
                        ctx.expr_aliases.insert(
                            format!("{}.{entry}", cls.name),
                            Expr::StringLit(lower_entry.clone(), cls.span),
                        );
                        entry_lits.push(quoted);
                        entry_call_args.push(crate::ast::CallArg {
                            name: None,
                            value: Expr::StringLit(lower_entry, cls.span),
                            span: cls.span,
                        });
                    }
                    if !entry_lits.is_empty() {
                        ctx.aliases.insert(
                            format!("{}.entries", cls.name),
                            format!("[{}]", entry_lits.join(", ")),
                        );
                        ctx.expr_aliases.insert(
                            format!("{}.entries", cls.name),
                            Expr::Call {
                                callee: Box::new(Expr::Ident("listOf".to_string(), cls.span)),
                                type_args: Vec::new(),
                                args: entry_call_args,
                                trailing_lambda: None,
                                span: cls.span,
                            },
                        );
                    }
                    if !cls.primary_params.is_empty() && !cls.enum_entries.is_empty() {
                        for (p_idx, param) in cls.primary_params.iter().enumerate() {
                            let mut branches = Vec::new();
                            for (e_idx, entry) in cls.enum_entries.iter().enumerate() {
                                let entry_args = cls
                                    .enum_entry_args
                                    .get(e_idx)
                                    .map(Vec::as_slice)
                                    .unwrap_or(&[]);
                                let arg_expr_opt = entry_args
                                    .iter()
                                    .find(|a| a.name.as_deref() == Some(param.name.as_str()))
                                    .map(|a| &a.value)
                                    .or_else(|| {
                                        entry_args
                                            .get(p_idx)
                                            .filter(|a| a.name.is_none())
                                            .map(|a| &a.value)
                                    })
                                    .or(param.default_value.as_ref());
                                if let Some(arg_expr) = arg_expr_opt {
                                    let val_js = ctx.lower_expr(arg_expr);
                                    ctx.aliases.insert(
                                        format!("{}.{entry}.{}", cls.name, param.name),
                                        val_js,
                                    );
                                    ctx.expr_aliases.insert(
                                        format!("{}.{entry}.{}", cls.name, param.name),
                                        arg_expr.clone(),
                                    );
                                    let is_last = e_idx + 1 == cls.enum_entries.len();
                                    branches.push(crate::ast::WhenBranch {
                                        conditions: if is_last {
                                            Vec::new()
                                        } else {
                                            vec![crate::ast::WhenCond::Expr(Expr::StringLit(
                                                entry.to_ascii_lowercase(),
                                                cls.span,
                                            ))]
                                        },
                                        is_else: is_last,
                                        body: vec![Stmt::Expr(arg_expr.clone())],
                                        span: cls.span,
                                    });
                                }
                            }
                            if !branches.is_empty() {
                                ctx.data_class_getters.insert(
                                    param.name.clone(),
                                    (
                                        Vec::new(),
                                        Expr::WhenExpr {
                                            subject: Some(Box::new(Expr::This(cls.span))),
                                            branches,
                                            span: cls.span,
                                        },
                                    ),
                                );
                            }
                        }
                    }
                }
                if !cls.is_object && !cls.is_enum && !cls.primary_params.is_empty() {
                    let field_names: Vec<String> =
                        cls.primary_params.iter().map(|p| p.name.clone()).collect();
                    for prop in &cls.properties {
                        if let Some(init) = &prop.init {
                            ctx.data_class_getters
                                .insert(prop.name.clone(), (field_names.clone(), init.clone()));
                        }
                    }
                    for method in &cls.methods {
                        ctx.data_class_methods
                            .insert(method.name.clone(), (field_names.clone(), method.clone()));
                    }
                } else {
                    for prop in &cls.properties {
                        if let Some(init) = &prop.init {
                            let val_js = ctx.lower_expr(init);
                            ctx.aliases.insert(prop.name.clone(), val_js.clone());
                            ctx.aliases.insert(format!("{}.{}", cls.name, prop.name), val_js);
                            ctx.expr_aliases.insert(prop.name.clone(), init.clone());
                            ctx.expr_aliases
                                .insert(format!("{}.{}", cls.name, prop.name), init.clone());
                            if ctx.is_list_expr(init) {
                                ctx.list_vars.insert(prop.name.clone());
                            }
                        }
                    }
                }
                if let Some(comp) = &cls.companion {
                    for prop in &comp.properties {
                        if let Some(init) = &prop.init {
                            let val_js = ctx.lower_expr(init);
                            ctx.aliases.insert(prop.name.clone(), val_js.clone());
                            ctx.aliases.insert(format!("{}.{}", cls.name, prop.name), val_js);
                            ctx.expr_aliases.insert(prop.name.clone(), init.clone());
                            ctx.expr_aliases
                                .insert(format!("{}.{}", cls.name, prop.name), init.clone());
                            if ctx.is_list_expr(init) {
                                ctx.list_vars.insert(prop.name.clone());
                            }
                        }
                    }
                    for method in &comp.methods {
                        ctx.helper_funs.insert(method.name.clone(), method.clone());
                    }
                }
            }
        }
    }
}

fn file_references_ident(file: &KotlinFile, target: &str) -> bool {
    for imp in &file.imports {
        if imp.path.ends_with(&format!(".{target}")) || imp.alias.as_deref() == Some(target) {
            return true;
        }
    }
    for decl in &file.declarations {
        match decl {
            TopDecl::Fun(f) => {
                if stmts_reference_ident(&f.body, target) {
                    return true;
                }
            }
            TopDecl::Class(cls) => {
                for m in &cls.methods {
                    if stmts_reference_ident(&m.body, target) {
                        return true;
                    }
                }
            }
            TopDecl::Property(_) => {}
        }
    }
    stmts_reference_ident(&file.top_statements, target)
}

pub(crate) fn stmts_reference_ident(stmts: &[Stmt], target: &str) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Prop(p) => p.init.as_ref().is_some_and(|e| expr_references_ident(e, target)),
        Stmt::LocalFun(f) => {
            stmts_reference_ident(&f.body, target)
                || f.expr_body.as_ref().is_some_and(|e| expr_references_ident(e, target))
        }
        Stmt::Assign { target: t, value, .. } => {
            expr_references_ident(t, target) || expr_references_ident(value, target)
        }
        Stmt::If { cond, then_branch, else_branch, .. } => {
            expr_references_ident(cond, target)
                || stmts_reference_ident(then_branch, target)
                || stmts_reference_ident(else_branch, target)
        }
        Stmt::When { subject, branches, .. } => {
            subject.as_ref().is_some_and(|e| expr_references_ident(e, target))
                || branches.iter().any(|b| {
                    b.conditions.iter().any(|c| when_cond_references_ident(c, target))
                        || stmts_reference_ident(&b.body, target)
                })
        }
        Stmt::For { iterable, body, .. } => {
            expr_references_ident(iterable, target) || stmts_reference_ident(body, target)
        }
        Stmt::While { cond, body, .. } => {
            expr_references_ident(cond, target) || stmts_reference_ident(body, target)
        }
        Stmt::Return { value, .. } => {
            value.as_ref().is_some_and(|e| expr_references_ident(e, target))
        }
        Stmt::Expr(e) => expr_references_ident(e, target),
    })
}

fn when_cond_references_ident(cond: &crate::ast::WhenCond, target: &str) -> bool {
    match cond {
        crate::ast::WhenCond::Expr(e) | crate::ast::WhenCond::In { expr: e, .. } => {
            expr_references_ident(e, target)
        }
        crate::ast::WhenCond::Is { .. } => false,
    }
}

pub(crate) fn expr_references_ident(expr: &Expr, target: &str) -> bool {
    match expr {
        Expr::Ident(id, _) => id == target,
        Expr::StringTemplate(parts, _) => parts.iter().any(|p| match p {
            crate::ast::StringPart::Interpolation(e) => expr_references_ident(e, target),
            crate::ast::StringPart::Literal(_) => false,
        }),
        Expr::Call { callee, args, trailing_lambda, .. } => {
            expr_references_ident(callee, target)
                || args.iter().any(|a| expr_references_ident(&a.value, target))
                || trailing_lambda.as_ref().is_some_and(|l| stmts_reference_ident(&l.body, target))
        }
        Expr::Member { target: recv, .. } => expr_references_ident(recv, target),
        Expr::Index { target: coll, index, .. } => {
            expr_references_ident(coll, target) || expr_references_ident(index, target)
        }
        Expr::Binary { left, right, .. } => {
            expr_references_ident(left, target) || expr_references_ident(right, target)
        }
        Expr::Unary { expr: inner, .. }
        | Expr::TypeCast { expr: inner, .. }
        | Expr::IsCheck { expr: inner, .. } => expr_references_ident(inner, target),
        Expr::Lambda(l) => stmts_reference_ident(&l.body, target),
        Expr::IfExpr { cond, then_branch, else_branch, .. } => {
            expr_references_ident(cond, target)
                || stmts_reference_ident(then_branch, target)
                || stmts_reference_ident(else_branch, target)
        }
        Expr::WhenExpr { subject, branches, .. } => {
            subject.as_ref().is_some_and(|e| expr_references_ident(e, target))
                || branches.iter().any(|b| {
                    b.conditions.iter().any(|c| when_cond_references_ident(c, target))
                        || stmts_reference_ident(&b.body, target)
                })
        }
        Expr::TryExpr { try_body, catch_body, .. } => {
            stmts_reference_ident(try_body, target) || stmts_reference_ident(catch_body, target)
        }
        _ => false,
    }
}

fn locate_screen_and_handlers<'a>(
    file: &'a KotlinFile,
) -> (Option<&'a Annotation>, Option<&'a str>, Option<&'a FunDecl>) {
    let mut screen_ann =
        file.file_annotations.iter().find(|a| a.name == "Screen" || a.name.ends_with(".Screen"));
    let mut screen_name = None;
    let mut entry_fn = None;

    for decl in &file.declarations {
        match decl {
            TopDecl::Fun(f) => {
                if let Some(ann) = f.screen_annotation() {
                    screen_ann = Some(ann);
                    screen_name = Some(f.name.as_str());
                    entry_fn = Some(f);
                }
            }
            TopDecl::Class(cls) => {
                if let Some(ann) = cls.screen_annotation() {
                    screen_ann = Some(ann);
                    screen_name = Some(cls.name.as_str());
                    for m in &cls.methods {
                        if m.is_composable() || m.name == "Content" {
                            entry_fn = Some(m);
                            break;
                        }
                    }
                }
            }
            TopDecl::Property(_) => {}
        }
    }

    if entry_fn.is_none() {
        // Prefer `EvalComponent` or a zero-parameter `@Composable fun` without receiver first
        for decl in &file.declarations {
            if let TopDecl::Fun(f) = decl {
                if f.is_composable()
                    && f.receiver_type.is_none()
                    && (f.name == "EvalComponent" || f.params.is_empty())
                {
                    screen_name = Some(f.name.as_str());
                    entry_fn = Some(f);
                    break;
                }
            }
        }
    }

    if entry_fn.is_none() {
        // Fallback to first `@Composable fun` without receiver (e.g. `LazyFeedItem`)
        for decl in &file.declarations {
            if let TopDecl::Fun(f) = decl {
                if f.is_composable() && f.receiver_type.is_none() {
                    screen_name = Some(f.name.as_str());
                    entry_fn = Some(f);
                    break;
                }
            }
        }
    }

    (screen_ann, screen_name, entry_fn)
}

fn is_mcp_app_annotation_name(name: &str) -> bool {
    matches!(name, "McpApp" | "McpAppMeta")
        || name.ends_with(".McpApp")
        || name.ends_with(".McpAppMeta")
}

pub fn locate_mcp_app_annotation(file: &KotlinFile) -> Option<&Annotation> {
    if let Some(ann) = file.file_annotations.iter().find(|a| is_mcp_app_annotation_name(&a.name)) {
        return Some(ann);
    }
    for decl in &file.declarations {
        match decl {
            TopDecl::Fun(f) => {
                if let Some(ann) =
                    f.annotations.iter().find(|a| is_mcp_app_annotation_name(&a.name))
                {
                    return Some(ann);
                }
            }
            TopDecl::Class(cls) => {
                if let Some(ann) =
                    cls.annotations.iter().find(|a| is_mcp_app_annotation_name(&a.name))
                {
                    return Some(ann);
                }
            }
            TopDecl::Property(_) => {}
        }
    }
    None
}

fn lower_mcp_app_annotation(ann: &Annotation, ctx: &ExprLowerContext) -> String {
    let mut fields = Vec::new();
    for (idx, arg) in ann.args.iter().enumerate() {
        let key = arg.name.as_deref().unwrap_or(if idx == 0 { "uri" } else { "" });
        if key.is_empty() {
            continue;
        }
        let val_js = lower_mcp_app_value_expr(&arg.value, ctx);
        fields.push(format!("{key}: {val_js}"));
    }
    format!("{{ {} }}", fields.join(", "))
}

fn lower_mcp_app_value_expr(expr: &Expr, ctx: &ExprLowerContext) -> String {
    if let Expr::Call { callee, args, .. } = expr {
        if let Expr::Ident(fn_name, _) = callee.as_ref() {
            match fn_name.as_str() {
                "McpApp" | "McpAppMeta" => {
                    let mut fields = Vec::new();
                    for (idx, arg) in args.iter().enumerate() {
                        let key = arg.name.as_deref().unwrap_or(if idx == 0 { "uri" } else { "" });
                        if !key.is_empty() {
                            fields.push(format!(
                                "{key}: {}",
                                lower_mcp_app_value_expr(&arg.value, ctx)
                            ));
                        }
                    }
                    return format!("{{ {} }}", fields.join(", "));
                }
                "McpAppCsp" => {
                    let mut fields = Vec::new();
                    for (idx, arg) in args.iter().enumerate() {
                        let key = arg.name.as_deref().unwrap_or(match idx {
                            0 => "connectDomains",
                            1 => "resourceDomains",
                            2 => "frameDomains",
                            3 => "baseUriDomains",
                            _ => "",
                        });
                        if !key.is_empty() {
                            fields.push(format!(
                                "{key}: {}",
                                lower_mcp_app_value_expr(&arg.value, ctx)
                            ));
                        }
                    }
                    return format!("{{ {} }}", fields.join(", "));
                }
                "McpAppEntrypoint" => {
                    let mut fields = Vec::new();
                    for (idx, arg) in args.iter().enumerate() {
                        let key = arg.name.as_deref().unwrap_or(match idx {
                            0 => "type",
                            1 => "title",
                            2 => "icon",
                            3 => "defaultArguments",
                            _ => "",
                        });
                        if !key.is_empty() {
                            fields.push(format!(
                                "{key}: {}",
                                lower_mcp_app_value_expr(&arg.value, ctx)
                            ));
                        }
                    }
                    return format!("{{ {} }}", fields.join(", "));
                }
                "listOf" | "arrayOf" | "mutableListOf" | "setOf" => {
                    let items: Vec<String> =
                        args.iter().map(|a| lower_mcp_app_value_expr(&a.value, ctx)).collect();
                    return format!("[{}]", items.join(", "));
                }
                _ => {}
            }
        }
    }
    ctx.lower_expr(expr)
}

fn lower_screen_entry_fn(
    fn_name: &str,
    func: &FunDecl,
    base_ctx: &ExprLowerContext,
    wrap_in_main: bool,
) -> String {
    let mut ctx = base_ctx.clone();
    // A screen's parameters are its props (the route loader's or mock data's keys), as a
    // Compose screen takes its data as arguments: `fun FeedScreen(newsFeed: List<...> =
    // emptyList())` reads `props.news_feed` (keys are the parameter names in snake_case, as
    // `JsonNamingStrategy.SnakeCase` maps them), falling back to the parameter's default.
    for param in &func.params {
        let read = format!("props.{}", crate::workspace::camel_to_snake(&param.name));
        let js = match &param.default_value {
            Some(default) => format!("({read} || {})", ctx.lower_expr(default)),
            None => read,
        };
        ctx.local_vars.remove(&param.name);
        ctx.aliases.insert(param.name.clone(), js);
        let is_list = param.type_ann.as_deref().is_some_and(|t| {
            let t = t.trim_end_matches('?');
            ["List<", "MutableList<", "Collection<", "Iterable<", "Array<"]
                .iter()
                .any(|p| t.starts_with(p))
        });
        if is_list {
            ctx.list_vars.insert(param.name.clone());
        }
    }
    let mut hooks = ExtractedHooks::default();
    extract_hooks_from_stmts(&func.body, &mut ctx, &mut hooks, true);

    let jsx_indent = if wrap_in_main { 6 } else { 4 };
    let jsx_lines = lower_stmt_list_to_jsx(&func.body, &ctx, &hooks, jsx_indent);

    let is_router_root = jsx_lines.first().is_some_and(|l| l.trim_start().starts_with("<Router"));

    let mut lines = Vec::new();
    lines.push(format!("export default function {fn_name}(props: any) {{"));
    let uses_i18n = hooks.needs_translation
        || hooks.derived_lines.iter().chain(jsx_lines.iter()).any(|l| l.contains("i18n."));
    if uses_i18n {
        lines.push("  const {t, i18n} = useTranslation();".to_string());
    }
    let needs_win_dims = hooks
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
    let helper_fn_lines = emit_referenced_js_helpers(&ctx, &hooks, &jsx_lines);
    let readers = [hooks.derived_lines.as_slice(), &helper_fn_lines].concat();
    lines.extend(scroll_link::used_hook_lines(&hooks.hook_lines, &readers, &jsx_lines));
    lines.extend(hooks.derived_lines.clone());
    lines.extend(helper_fn_lines);
    lines.push("  return (".to_string());
    if wrap_in_main {
        if is_router_root {
            lines.push(
                "    <main style={{width: '100%', height: '100%', display: 'flex', flexDirection: 'column'}}>"
                    .to_string(),
            );
        } else {
            lines.push("    <main>".to_string());
        }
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

/// Returns `true` when `func` calls itself directly by name.
pub fn fun_is_recursive(func: &FunDecl) -> bool {
    if let Some(eb) = &func.expr_body {
        return expr_references_ident(eb, &func.name);
    }
    stmts_reference_ident(&func.body, &func.name)
}

/// Returns `true` when `func` calls itself directly or mutually through `helpers`.
pub fn fun_is_recursive_in_map(
    func: &FunDecl,
    helpers: &std::collections::BTreeMap<String, FunDecl>,
) -> bool {
    if fun_is_recursive(func) {
        return true;
    }
    fn reaches_target<'a>(
        cur: &'a FunDecl,
        target: &str,
        helpers: &'a std::collections::BTreeMap<String, FunDecl>,
        visited: &mut std::collections::BTreeSet<&'a str>,
    ) -> bool {
        let refs_name = |name: &str| {
            cur.expr_body.as_ref().is_some_and(|eb| expr_references_ident(eb, name))
                || stmts_reference_ident(&cur.body, name)
        };
        if refs_name(target) {
            return true;
        }
        for (other_name, other_fn) in helpers {
            if visited.contains(other_name.as_str()) {
                continue;
            }
            if refs_name(other_name) {
                visited.insert(other_name.as_str());
                if reaches_target(other_fn, target, helpers, visited) {
                    return true;
                }
            }
        }
        false
    }
    let mut visited = std::collections::BTreeSet::new();
    visited.insert(func.name.as_str());
    reaches_target(func, &func.name, helpers, &mut visited)
}

/// Collects canonical state keys mutated directly or transitively by `func`, respecting
/// parameter and local variable shadowing.
pub fn collect_mutated_state_keys_in_fun(
    func: &FunDecl,
    helpers: &std::collections::BTreeMap<String, FunDecl>,
    hooks: &ExtractedHooks,
) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    let mut visited_fns = std::collections::BTreeSet::new();
    visited_fns.insert(func.name.clone());
    collect_mutated_keys_in_fun_inner(func, helpers, hooks, &mut visited_fns, &mut out);
    out
}

fn collect_mutated_keys_in_fun_inner(
    func: &FunDecl,
    helpers: &std::collections::BTreeMap<String, FunDecl>,
    hooks: &ExtractedHooks,
    visited_fns: &mut std::collections::BTreeSet<String>,
    out: &mut std::collections::BTreeSet<String>,
) {
    let mut shadowed: std::collections::BTreeSet<String> =
        func.params.iter().map(|p| p.name.clone()).collect();
    if let Some(eb) = &func.expr_body {
        collect_mutated_keys_in_expr(eb, &shadowed, helpers, hooks, visited_fns, out);
    }
    collect_mutated_keys_in_stmts(&func.body, &mut shadowed, helpers, hooks, visited_fns, out);
}

fn record_if_unshadowed_state(
    id: &str,
    shadowed: &std::collections::BTreeSet<String>,
    hooks: &ExtractedHooks,
    out: &mut std::collections::BTreeSet<String>,
) {
    if shadowed.contains(id) {
        return;
    }
    let canonical = hooks.resolve_state_ident(id);
    if hooks.state_keys.contains(canonical) || hooks.var_to_state_ident.contains_key(id) {
        out.insert(canonical.to_string());
    }
}

fn collect_mutated_keys_in_stmts(
    stmts: &[Stmt],
    shadowed: &mut std::collections::BTreeSet<String>,
    helpers: &std::collections::BTreeMap<String, FunDecl>,
    hooks: &ExtractedHooks,
    visited_fns: &mut std::collections::BTreeSet<String>,
    out: &mut std::collections::BTreeSet<String>,
) {
    for s in stmts {
        match s {
            Stmt::Prop(p) => {
                if let Some(init) = &p.init {
                    collect_mutated_keys_in_expr(init, shadowed, helpers, hooks, visited_fns, out);
                }
                shadowed.insert(p.name.clone());
                for dn in &p.destructured_names {
                    shadowed.insert(dn.clone());
                }
            }
            Stmt::LocalFun(f) => {
                let mut local_helpers = helpers.clone();
                local_helpers.insert(f.name.clone(), f.clone());
                if visited_fns.insert(f.name.clone()) {
                    collect_mutated_keys_in_fun_inner(f, &local_helpers, hooks, visited_fns, out);
                }
            }
            Stmt::Assign { target, value, .. } => {
                match target {
                    Expr::Ident(id, _) => record_if_unshadowed_state(id, shadowed, hooks, out),
                    Expr::Member { target: inner, name, .. } if name == "value" => {
                        if let Expr::Ident(id, _) = inner.as_ref() {
                            record_if_unshadowed_state(id, shadowed, hooks, out);
                        }
                    }
                    Expr::Index { target: coll, index, .. } => {
                        collect_mutated_keys_in_expr(
                            index,
                            shadowed,
                            helpers,
                            hooks,
                            visited_fns,
                            out,
                        );
                        match coll.as_ref() {
                            Expr::Ident(id, _) => {
                                record_if_unshadowed_state(id, shadowed, hooks, out);
                            }
                            Expr::Index { target: outer, index: r_idx, .. } => {
                                collect_mutated_keys_in_expr(
                                    r_idx,
                                    shadowed,
                                    helpers,
                                    hooks,
                                    visited_fns,
                                    out,
                                );
                                if let Expr::Ident(id, _) = outer.as_ref() {
                                    record_if_unshadowed_state(id, shadowed, hooks, out);
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
                collect_mutated_keys_in_expr(value, shadowed, helpers, hooks, visited_fns, out);
            }
            Stmt::If { cond, then_branch, else_branch, .. } => {
                collect_mutated_keys_in_expr(cond, shadowed, helpers, hooks, visited_fns, out);
                let mut t_sh = shadowed.clone();
                collect_mutated_keys_in_stmts(
                    then_branch,
                    &mut t_sh,
                    helpers,
                    hooks,
                    visited_fns,
                    out,
                );
                let mut e_sh = shadowed.clone();
                collect_mutated_keys_in_stmts(
                    else_branch,
                    &mut e_sh,
                    helpers,
                    hooks,
                    visited_fns,
                    out,
                );
            }
            Stmt::When { subject, branches, .. } => {
                if let Some(subj) = subject {
                    collect_mutated_keys_in_expr(subj, shadowed, helpers, hooks, visited_fns, out);
                }
                for b in branches {
                    let mut b_sh = shadowed.clone();
                    collect_mutated_keys_in_stmts(
                        &b.body,
                        &mut b_sh,
                        helpers,
                        hooks,
                        visited_fns,
                        out,
                    );
                }
            }
            Stmt::For { vars, iterable, body, .. } => {
                collect_mutated_keys_in_expr(iterable, shadowed, helpers, hooks, visited_fns, out);
                let mut f_sh = shadowed.clone();
                for v in vars {
                    f_sh.insert(v.clone());
                }
                collect_mutated_keys_in_stmts(body, &mut f_sh, helpers, hooks, visited_fns, out);
            }
            Stmt::While { cond, body, .. } => {
                collect_mutated_keys_in_expr(cond, shadowed, helpers, hooks, visited_fns, out);
                let mut w_sh = shadowed.clone();
                collect_mutated_keys_in_stmts(body, &mut w_sh, helpers, hooks, visited_fns, out);
            }
            Stmt::Return { value: Some(v), .. } => {
                collect_mutated_keys_in_expr(v, shadowed, helpers, hooks, visited_fns, out);
            }
            Stmt::Return { value: None, .. } => {}
            Stmt::Expr(e) => {
                collect_mutated_keys_in_expr(e, shadowed, helpers, hooks, visited_fns, out);
            }
        }
    }
}

fn collect_mutated_keys_in_expr(
    expr: &Expr,
    shadowed: &std::collections::BTreeSet<String>,
    helpers: &std::collections::BTreeMap<String, FunDecl>,
    hooks: &ExtractedHooks,
    visited_fns: &mut std::collections::BTreeSet<String>,
    out: &mut std::collections::BTreeSet<String>,
) {
    match expr {
        Expr::Unary {
            op:
                crate::ast::UnaryOp::PostInc
                | crate::ast::UnaryOp::PreInc
                | crate::ast::UnaryOp::PostDec
                | crate::ast::UnaryOp::PreDec,
            expr: inner,
            ..
        } => {
            if let Expr::Ident(id, _) = inner.as_ref() {
                record_if_unshadowed_state(id, shadowed, hooks, out);
            }
        }
        Expr::Call { callee, args, trailing_lambda, .. } => {
            match callee.as_ref() {
                Expr::Member { target, name, .. } => {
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
                            | "remove"
                            | "fill"
                            | "clear"
                    ) {
                        if let Expr::Ident(id, _) = target.as_ref() {
                            record_if_unshadowed_state(id, shadowed, hooks, out);
                        }
                    }
                    collect_mutated_keys_in_expr(
                        target,
                        shadowed,
                        helpers,
                        hooks,
                        visited_fns,
                        out,
                    );
                }
                Expr::Ident(fn_name, _) => {
                    if matches!(
                        fn_name.as_str(),
                        "setState" | "updateState" | "SetState" | "toggleState" | "ToggleState"
                    ) {
                        if let Some(first) = args.first() {
                            if let Expr::StringLit(k, _) = &first.value {
                                out.insert(hooks.resolve_state_ident(k).to_string());
                            }
                        }
                    } else if !shadowed.contains(fn_name) {
                        if let Some(helper) = helpers.get(fn_name) {
                            if visited_fns.insert(fn_name.clone()) {
                                collect_mutated_keys_in_fun_inner(
                                    helper,
                                    helpers,
                                    hooks,
                                    visited_fns,
                                    out,
                                );
                            }
                        }
                    }
                }
                other => {
                    collect_mutated_keys_in_expr(other, shadowed, helpers, hooks, visited_fns, out);
                }
            }
            for a in args {
                collect_mutated_keys_in_expr(&a.value, shadowed, helpers, hooks, visited_fns, out);
            }
            if let Some(tl) = trailing_lambda {
                let mut l_sh = shadowed.clone();
                for p in &tl.params {
                    match p {
                        crate::ast::LambdaParam::Single(n) => {
                            l_sh.insert(n.clone());
                        }
                        crate::ast::LambdaParam::Destructured(ns) => {
                            for n in ns {
                                l_sh.insert(n.clone());
                            }
                        }
                    }
                }
                collect_mutated_keys_in_stmts(
                    &tl.body,
                    &mut l_sh,
                    helpers,
                    hooks,
                    visited_fns,
                    out,
                );
            }
        }
        Expr::Lambda(tl) => {
            let mut l_sh = shadowed.clone();
            for p in &tl.params {
                match p {
                    crate::ast::LambdaParam::Single(n) => {
                        l_sh.insert(n.clone());
                    }
                    crate::ast::LambdaParam::Destructured(ns) => {
                        for n in ns {
                            l_sh.insert(n.clone());
                        }
                    }
                }
            }
            collect_mutated_keys_in_stmts(&tl.body, &mut l_sh, helpers, hooks, visited_fns, out);
        }
        Expr::IfExpr { cond, then_branch, else_branch, .. } => {
            collect_mutated_keys_in_expr(cond, shadowed, helpers, hooks, visited_fns, out);
            let mut t_sh = shadowed.clone();
            collect_mutated_keys_in_stmts(then_branch, &mut t_sh, helpers, hooks, visited_fns, out);
            let mut e_sh = shadowed.clone();
            collect_mutated_keys_in_stmts(else_branch, &mut e_sh, helpers, hooks, visited_fns, out);
        }
        Expr::WhenExpr { subject, branches, .. } => {
            if let Some(subj) = subject {
                collect_mutated_keys_in_expr(subj, shadowed, helpers, hooks, visited_fns, out);
            }
            for b in branches {
                let mut b_sh = shadowed.clone();
                collect_mutated_keys_in_stmts(&b.body, &mut b_sh, helpers, hooks, visited_fns, out);
            }
        }
        Expr::TryExpr { try_body, catch_body, .. } => {
            let mut t_sh = shadowed.clone();
            collect_mutated_keys_in_stmts(try_body, &mut t_sh, helpers, hooks, visited_fns, out);
            let mut c_sh = shadowed.clone();
            c_sh.insert("e".to_string());
            collect_mutated_keys_in_stmts(catch_body, &mut c_sh, helpers, hooks, visited_fns, out);
        }
        Expr::Binary { left, right, .. } => {
            collect_mutated_keys_in_expr(left, shadowed, helpers, hooks, visited_fns, out);
            collect_mutated_keys_in_expr(right, shadowed, helpers, hooks, visited_fns, out);
        }
        Expr::Unary { expr: inner, .. }
        | Expr::TypeCast { expr: inner, .. }
        | Expr::IsCheck { expr: inner, .. }
        | Expr::Member { target: inner, .. } => {
            collect_mutated_keys_in_expr(inner, shadowed, helpers, hooks, visited_fns, out);
        }
        Expr::Index { target, index, .. } => {
            collect_mutated_keys_in_expr(target, shadowed, helpers, hooks, visited_fns, out);
            collect_mutated_keys_in_expr(index, shadowed, helpers, hooks, visited_fns, out);
        }
        Expr::StringTemplate(parts, _) => {
            for p in parts {
                if let crate::ast::StringPart::Interpolation(e) = p {
                    collect_mutated_keys_in_expr(e, shadowed, helpers, hooks, visited_fns, out);
                }
            }
        }
        _ => {}
    }
}

/// Emits JS `function` declarations inside the component function for any non-`@Composable`
/// helper in `ctx.helper_funs` that was not inlined at the call site (e.g., helpers with
/// loops, `StringBuilder`, `try/catch`, state mutations, or recursion).
pub fn emit_referenced_js_helpers(
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    jsx_lines: &[String],
) -> Vec<String> {
    let mut combined = String::new();
    for l in hooks.hook_lines.iter().chain(hooks.derived_lines.iter()).chain(jsx_lines.iter()) {
        combined.push_str(l);
        combined.push('\n');
    }
    let mut out = Vec::new();
    let mut emitted = std::collections::BTreeSet::new();
    loop {
        let mut added = false;
        for (name, helper) in &ctx.helper_funs {
            if emitted.contains(name) {
                continue;
            }
            let call_needle = format!("{name}(");
            if combined.contains(&call_needle) {
                let fn_js = lower_js_helper_fn_with_hooks(helper, ctx, Some(hooks), "  ");
                combined.push_str(&fn_js);
                combined.push('\n');
                out.push(fn_js);
                emitted.insert(name.clone());
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    out
}

pub(crate) fn lower_js_helper_fn_with_hooks(
    func: &FunDecl,
    base_ctx: &ExprLowerContext,
    hooks: Option<&ExtractedHooks>,
    indent: &str,
) -> String {
    let mut hctx = base_ctx.clone();
    let mut params = Vec::new();
    for p in &func.params {
        hctx.local_vars.insert(p.name.clone());
        hctx.aliases.remove(&p.name);
        hctx.expr_aliases.remove(&p.name);
        if matches!(p.type_ann.as_deref(), Some("Int" | "Long")) {
            hctx.int_vars.insert(p.name.clone());
        } else {
            hctx.int_vars.remove(&p.name);
        }
        if p.type_ann.as_deref().is_some_and(|t| {
            t.starts_with("List<")
                || t.starts_with("MutableList<")
                || t.starts_with("ArrayDeque<")
                || t.starts_with("Set<")
                || t.starts_with("HashSet<")
                || t.starts_with("LinkedHashSet<")
                || t.starts_with("Array<")
                || matches!(
                    t,
                    "IntArray" | "LongArray" | "FloatArray" | "DoubleArray" | "BooleanArray"
                )
        }) {
            hctx.list_vars.insert(p.name.clone());
        } else {
            hctx.list_vars.remove(&p.name);
        }
        if let Some(def) = &p.default_value {
            params.push(format!("{} = {}", p.name, hctx.lower_expr(def)));
        } else {
            params.push(p.name.clone());
        }
    }
    let mut sb_vars = std::collections::BTreeSet::new();
    let is_unit_return = func.return_type.is_none() || func.return_type.as_deref() == Some("Unit");
    let body_stmts = if let Some(eb) = &func.expr_body {
        if let Some(h) = hooks {
            if let Some(mut_js) =
                try_lower_helper_state_mutation_stmt(&Stmt::Expr(eb.clone()), &hctx, h)
            {
                if is_unit_return {
                    vec![mut_js]
                } else {
                    vec![mut_js, "return undefined;".to_string()]
                }
            } else if is_unit_return {
                vec![format!("{};", hctx.lower_expr(eb))]
            } else {
                vec![format!("return {};", hctx.lower_expr(eb))]
            }
        } else {
            vec![format!("return {};", hctx.lower_expr(eb))]
        }
    } else {
        lower_js_helper_stmts(&func.body, &mut hctx, &mut sb_vars, hooks, !is_unit_return)
    };
    format!("{indent}function {}({}) {{ {} }}", func.name, params.join(", "), body_stmts.join(" "))
}

fn make_state_updater_ctx(ctx: &ExprLowerContext, sv: &str, canonical: &str) -> ExprLowerContext {
    let mut u_ctx = ctx.clone();
    u_ctx.local_vars.remove(sv);
    u_ctx.local_vars.remove(canonical);
    u_ctx.expr_aliases.remove(sv);
    u_ctx.expr_aliases.remove(canonical);
    u_ctx.aliases.insert(sv.to_string(), "__prev".to_string());
    u_ctx.aliases.insert(canonical.to_string(), "__prev".to_string());
    u_ctx
}

fn try_lower_helper_state_mutation_stmt(
    stmt: &Stmt,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> Option<String> {
    let is_unshadowed_state = |id: &str| -> bool {
        if ctx.local_vars.contains(id) {
            return false;
        }
        let canonical = hooks.resolve_state_ident(id);
        hooks.state_keys.contains(canonical) || hooks.var_to_state_ident.contains_key(id)
    };
    match stmt {
        Stmt::Assign { target, op, value, .. } => {
            let direct_sv = match target {
                Expr::Ident(name, _) => Some(name.as_str()),
                Expr::Member { target: inner, name, .. } if name == "value" => match inner.as_ref()
                {
                    Expr::Ident(n, _) => Some(n.as_str()),
                    _ => None,
                },
                _ => None,
            };
            if let Some(sv) = direct_sv {
                if is_unshadowed_state(sv) {
                    let canonical = hooks.resolve_state_ident(sv);
                    let setter = hooks.setter_for(sv);
                    let refs_self = expr_references_ident(value, sv)
                        || expr_references_ident(value, canonical)
                        || *op != crate::ast::AssignOp::Assign;
                    if !refs_self {
                        let rhs = ctx.lower_expr(value);
                        return Some(format!("{setter}({rhs});"));
                    }
                    let u_ctx = make_state_updater_ctx(ctx, sv, canonical);
                    let rhs = u_ctx.lower_expr(value);
                    let new_val = match op {
                        crate::ast::AssignOp::Assign => rhs,
                        crate::ast::AssignOp::AddAssign => {
                            if ctx.list_vars.contains(sv) || ctx.list_vars.contains(canonical) {
                                if u_ctx.is_list_expr(value) {
                                    format!("[...__prev, ...{rhs}]")
                                } else {
                                    format!("[...__prev, {rhs}]")
                                }
                            } else {
                                format!("__prev + ({rhs})")
                            }
                        }
                        crate::ast::AssignOp::SubAssign => format!("__prev - ({rhs})"),
                        crate::ast::AssignOp::MulAssign => format!("__prev * ({rhs})"),
                        crate::ast::AssignOp::DivAssign => format!("__prev / ({rhs})"),
                        crate::ast::AssignOp::RemAssign => format!("__prev % ({rhs})"),
                    };
                    return Some(format!("{setter}((__prev: any) => ({new_val}));"));
                }
            }
            if let Expr::Index { target: coll_target, index: idx_expr, .. } = target {
                if let Expr::Ident(sv, _) = coll_target.as_ref() {
                    if is_unshadowed_state(sv) {
                        let canonical = hooks.resolve_state_ident(sv);
                        let setter = hooks.setter_for(sv);
                        let u_ctx = make_state_updater_ctx(ctx, sv, canonical);
                        let idx_js = u_ctx.lower_expr(idx_expr);
                        let rhs_js = u_ctx.lower_expr(value);
                        let elem_rhs = match op {
                            crate::ast::AssignOp::Assign => rhs_js,
                            crate::ast::AssignOp::AddAssign => format!("(__v + ({rhs_js}))"),
                            crate::ast::AssignOp::SubAssign => format!("(__v - ({rhs_js}))"),
                            crate::ast::AssignOp::MulAssign => format!("(__v * ({rhs_js}))"),
                            crate::ast::AssignOp::DivAssign => format!("(__v / ({rhs_js}))"),
                            crate::ast::AssignOp::RemAssign => format!("(__v % ({rhs_js}))"),
                        };
                        return Some(format!(
                            "{setter}((__prev: any) => __prev.map((__v: any, __i: number) => __i === {idx_js} ? {elem_rhs} : __v));"
                        ));
                    }
                } else if let Expr::Index { target: outer_coll, index: row_idx_expr, .. } =
                    coll_target.as_ref()
                {
                    if let Expr::Ident(sv, _) = outer_coll.as_ref() {
                        if is_unshadowed_state(sv) {
                            let canonical = hooks.resolve_state_ident(sv);
                            let setter = hooks.setter_for(sv);
                            let u_ctx = make_state_updater_ctx(ctx, sv, canonical);
                            let r_js = u_ctx.lower_expr(row_idx_expr);
                            let c_js = u_ctx.lower_expr(idx_expr);
                            let rhs_js = u_ctx.lower_expr(value);
                            let elem_rhs = match op {
                                crate::ast::AssignOp::Assign => rhs_js,
                                crate::ast::AssignOp::AddAssign => format!("(__v + ({rhs_js}))"),
                                crate::ast::AssignOp::SubAssign => format!("(__v - ({rhs_js}))"),
                                crate::ast::AssignOp::MulAssign => format!("(__v * ({rhs_js}))"),
                                crate::ast::AssignOp::DivAssign => format!("(__v / ({rhs_js}))"),
                                crate::ast::AssignOp::RemAssign => format!("(__v % ({rhs_js}))"),
                            };
                            return Some(format!(
                                "{setter}((__prev: any) => __prev.map((__row: any, __r: number) => __r === {r_js} ? __row.map((__v: any, __c: number) => __c === {c_js} ? {elem_rhs} : __v) : __row));"
                            ));
                        }
                    }
                }
            }
            None
        }
        Stmt::Expr(Expr::Unary {
            op:
                op @ (crate::ast::UnaryOp::PostInc
                | crate::ast::UnaryOp::PreInc
                | crate::ast::UnaryOp::PostDec
                | crate::ast::UnaryOp::PreDec),
            expr: inner,
            ..
        }) => {
            if let Expr::Ident(sv, _) = inner.as_ref() {
                if is_unshadowed_state(sv) {
                    let setter = hooks.setter_for(sv);
                    let delta =
                        if matches!(op, crate::ast::UnaryOp::PostInc | crate::ast::UnaryOp::PreInc)
                        {
                            "+"
                        } else {
                            "-"
                        };
                    return Some(format!("{setter}((__prev: any) => __prev {delta} 1);"));
                }
            }
            None
        }
        Stmt::Expr(Expr::Call { callee, args, trailing_lambda: None, .. }) => match callee.as_ref()
        {
            Expr::Member { target, name, .. } => {
                let Expr::Ident(sv, _) = target.as_ref() else {
                    return None;
                };
                if !is_unshadowed_state(sv) {
                    return None;
                }
                let canonical = hooks.resolve_state_ident(sv);
                let setter = hooks.setter_for(sv);
                let u_ctx = make_state_updater_ctx(ctx, sv, canonical);
                let upd = match name.as_str() {
                    "add" | "addLast" if args.len() == 1 => {
                        let item_js = u_ctx.lower_expr(&args[0].value);
                        Some(format!("{setter}((__prev: any) => [...__prev, {item_js}]);"))
                    }
                    "addFirst" if args.len() == 1 => {
                        let item_js = u_ctx.lower_expr(&args[0].value);
                        Some(format!("{setter}((__prev: any) => [{item_js}, ...__prev]);"))
                    }
                    "addAll" if args.len() == 1 => {
                        let items_js = u_ctx.lower_expr(&args[0].value);
                        Some(format!("{setter}((__prev: any) => [...__prev, ...{items_js}]);"))
                    }
                    "removeFirst" | "removeFirstOrNull" if args.is_empty() => {
                        Some(format!("{setter}((__prev: any) => __prev.slice(1));"))
                    }
                    "removeLast" | "removeLastOrNull" if args.is_empty() => {
                        Some(format!("{setter}((__prev: any) => __prev.slice(0, -1));"))
                    }
                    "removeAt" if args.len() == 1 => {
                        let idx_js = u_ctx.lower_expr(&args[0].value);
                        Some(format!(
                            "{setter}((__prev: any) => __prev.filter((_: any, __i: number) => __i !== {idx_js}));"
                        ))
                    }
                    "remove" if args.len() == 1 => {
                        let item_js = u_ctx.lower_expr(&args[0].value);
                        Some(format!(
                            "{setter}((__prev: any) => __prev.filter((__v: any) => __v !== {item_js}));"
                        ))
                    }
                    "fill" if args.len() == 1 => {
                        let val_js = u_ctx.lower_expr(&args[0].value);
                        Some(format!("{setter}((__prev: any) => __prev.map(() => {val_js}));"))
                    }
                    "clear" if args.is_empty() => Some(format!("{setter}([]);")),
                    _ => None,
                };
                upd
            }
            Expr::Ident(fn_name, _)
                if matches!(
                    fn_name.as_str(),
                    "setState" | "updateState" | "SetState" | "toggleState" | "ToggleState"
                ) =>
            {
                let lowered =
                    crate::lower::actions::lower_action_stmt_block(&[stmt.clone()], ctx, hooks);
                (!lowered.is_empty()).then(|| format!("{};", lowered.join("; ")))
            }
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn lower_js_helper_stmts(
    stmts: &[Stmt],
    ctx: &mut ExprLowerContext,
    sb_vars: &mut std::collections::BTreeSet<String>,
    hooks: Option<&ExtractedHooks>,
    is_tail: bool,
) -> Vec<String> {
    let mut out = Vec::new();
    for (idx, stmt) in stmts.iter().enumerate() {
        let is_last = is_tail && idx + 1 == stmts.len();
        if let Some(h) = hooks {
            if let Some(mut_js) = try_lower_helper_state_mutation_stmt(stmt, ctx, h) {
                out.push(mut_js);
                continue;
            }
        }
        match stmt {
            Stmt::LocalFun(nested) => {
                ctx.helper_funs.insert(nested.name.clone(), nested.clone());
                let mutates = hooks.is_some_and(|h| {
                    !collect_mutated_state_keys_in_fun(nested, &ctx.helper_funs, h).is_empty()
                });
                if fun_is_recursive_in_map(nested, &ctx.helper_funs)
                    || !crate::expr::can_inline_helper_as_expr(nested)
                    || mutates
                {
                    out.push(lower_js_helper_fn_with_hooks(nested, ctx, hooks, ""));
                }
            }
            Stmt::Prop(prop) => {
                ctx.local_vars.insert(prop.name.clone());
                ctx.aliases.remove(&prop.name);
                ctx.expr_aliases.remove(&prop.name);
                if let Some(init) = &prop.init {
                    if ctx.is_list_expr(init) {
                        ctx.list_vars.insert(prop.name.clone());
                    }
                    if ctx.is_int_expr(init)
                        || matches!(prop.type_ann.as_deref(), Some("Int" | "Long"))
                    {
                        ctx.int_vars.insert(prop.name.clone());
                    } else {
                        ctx.int_vars.remove(&prop.name);
                    }
                }
                if let Some(Expr::Binary { op: crate::ast::BinOp::Elvis, left, right, .. }) =
                    &prop.init
                {
                    if let Expr::Call { callee, args, .. } = right.as_ref() {
                        if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "__aether_return") {
                            let kw = if prop.is_var { "let" } else { "const" };
                            let lhs_js = ctx.lower_expr(left);
                            let ret_js = args
                                .first()
                                .map(|a| format!(" {}", ctx.lower_expr(&a.value)))
                                .unwrap_or_default();
                            out.push(format!(
                                "{kw} {} = {lhs_js}; if ({} == null || Number.isNaN({})) {{ return{ret_js}; }}",
                                prop.name, prop.name, prop.name
                            ));
                            continue;
                        }
                    }
                }
                if let Some(Expr::Call { callee, args, .. }) = &prop.init {
                    if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "StringBuilder") {
                        sb_vars.insert(prop.name.clone());
                        let init_s = args
                            .first()
                            .map(|a| format!("String({})", ctx.lower_expr(&a.value)))
                            .unwrap_or_else(|| "''".to_string());
                        out.push(format!("let {} = {init_s};", prop.name));
                        continue;
                    }
                }
                let kw = if prop.is_var { "let" } else { "const" };
                let init_js = prop
                    .init
                    .as_ref()
                    .map(|e| ctx.lower_expr(e))
                    .unwrap_or_else(|| "null".to_string());
                if !prop.destructured_names.is_empty() {
                    if let Some(init) = &prop.init {
                        let tmp_var = format!("__destruct_{}", prop.name);
                        out.push(format!("const {tmp_var} = {init_js};"));
                        ctx.bind_destructured_prop(&prop.destructured_names, init, &tmp_var);
                        continue;
                    }
                }
                out.push(format!("{kw} {} = {init_js};", prop.name));
            }
            Stmt::Assign { target, op, value, .. } => {
                let lhs = ctx.lower_expr(target);
                let rhs = ctx.lower_expr(value);
                let op_str = match op {
                    crate::ast::AssignOp::Assign => "=",
                    crate::ast::AssignOp::AddAssign => "+=",
                    crate::ast::AssignOp::SubAssign => "-=",
                    crate::ast::AssignOp::MulAssign => "*=",
                    crate::ast::AssignOp::DivAssign => "/=",
                    crate::ast::AssignOp::RemAssign => "%=",
                };
                out.push(format!("{lhs} {op_str} {rhs};"));
            }
            Stmt::If { cond, then_branch, else_branch, .. } => {
                let c = ctx.lower_expr(cond);
                let mut t_ctx = ctx.clone();
                let t_stmts =
                    lower_js_helper_stmts(then_branch, &mut t_ctx, sb_vars, hooks, is_last);
                if else_branch.is_empty() {
                    out.push(format!("if ({c}) {{ {} }}", t_stmts.join(" ")));
                } else {
                    let mut e_ctx = ctx.clone();
                    let e_stmts =
                        lower_js_helper_stmts(else_branch, &mut e_ctx, sb_vars, hooks, is_last);
                    out.push(format!(
                        "if ({c}) {{ {} }} else {{ {} }}",
                        t_stmts.join(" "),
                        e_stmts.join(" ")
                    ));
                }
            }
            Stmt::When { subject, branches, .. } => {
                let subj_js = subject.as_ref().map(|s| ctx.lower_expr(s));
                let mut chain = String::new();
                for (b_idx, branch) in branches.iter().enumerate() {
                    let mut b_ctx = ctx.clone();
                    let body_s =
                        lower_js_helper_stmts(&branch.body, &mut b_ctx, sb_vars, hooks, is_last);
                    let body_js = body_s.join(" ");
                    if branch.is_else || branch.conditions.is_empty() {
                        if chain.is_empty() {
                            chain.push_str(&body_js);
                        } else {
                            chain.push_str(&format!(" else {{ {body_js} }}"));
                        }
                        break;
                    }
                    let conds: Vec<String> = branch
                        .conditions
                        .iter()
                        .map(|c| match c {
                            crate::ast::WhenCond::Expr(e) => {
                                let rhs = ctx.lower_expr(e);
                                if let Some(s) = &subj_js {
                                    format!("({s} === {rhs})")
                                } else {
                                    rhs
                                }
                            }
                            crate::ast::WhenCond::In { negated, expr } => {
                                let s = subj_js.as_deref().unwrap_or("true");
                                ctx.lower_in_condition(s, expr, *negated)
                            }
                            crate::ast::WhenCond::Is { .. } => "true".to_string(),
                        })
                        .collect();
                    let cond_str = conds.join(" || ");
                    if b_idx == 0 {
                        chain.push_str(&format!("if ({cond_str}) {{ {body_js} }}"));
                    } else {
                        chain.push_str(&format!(" else if ({cond_str}) {{ {body_js} }}"));
                    }
                }
                if !chain.is_empty() {
                    out.push(chain);
                }
            }
            Stmt::For { vars, iterable, body, .. } => {
                let mut loop_ctx = ctx.clone();
                for v in vars {
                    loop_ctx.local_vars.insert(v.clone());
                    loop_ctx.aliases.remove(v);
                    loop_ctx.expr_aliases.remove(v);
                }
                if let Some(first_v) = vars.first() {
                    if matches!(
                        ctx.resolve_expr(iterable),
                        Expr::Binary {
                            op: crate::ast::BinOp::Range | crate::ast::BinOp::RangeUntil,
                            ..
                        } | Expr::Member { .. }
                    ) {
                        loop_ctx.int_vars.insert(first_v.clone());
                    }
                }
                let header = format_js_for_header(vars, iterable, ctx);
                let body_s = lower_js_helper_stmts(body, &mut loop_ctx, sb_vars, hooks, false);
                out.push(format!("for ({header}) {{ {} }}", body_s.join(" ")));
            }
            Stmt::While { cond, body, .. } => {
                let cond_js = ctx.lower_expr(cond);
                let mut loop_ctx = ctx.clone();
                let body_s = lower_js_helper_stmts(body, &mut loop_ctx, sb_vars, hooks, false);
                out.push(format!("while ({cond_js}) {{ {} }}", body_s.join(" ")));
            }
            Stmt::Return { value: Some(Expr::TryExpr { try_body, catch_body, .. }), .. }
            | Stmt::Expr(Expr::TryExpr { try_body, catch_body, .. }) => {
                let mut t_ctx = ctx.clone();
                let t_s = lower_js_helper_stmts(
                    try_body,
                    &mut t_ctx,
                    sb_vars,
                    hooks,
                    !is_tail || is_last,
                );
                let mut c_ctx = ctx.clone();
                c_ctx.local_vars.insert("e".to_string());
                let c_s = lower_js_helper_stmts(
                    catch_body,
                    &mut c_ctx,
                    sb_vars,
                    hooks,
                    !is_tail || is_last,
                );
                out.push(format!("try {{ {} }} catch (e) {{ {} }}", t_s.join(" "), c_s.join(" ")));
            }
            Stmt::Return { value: Some(val), .. } => {
                let val_js = lower_sb_aware_return(val, ctx, sb_vars);
                out.push(format!("return {val_js};"));
            }
            Stmt::Return { value: None, .. } => {
                out.push("return;".to_string());
            }
            Stmt::Expr(expr) => {
                if let Some(loop_stmt) = try_desugar_loop_call_stmt(expr) {
                    out.extend(lower_js_helper_stmts(&[loop_stmt], ctx, sb_vars, hooks, false));
                    continue;
                }
                if let Expr::Call { callee, args, .. } = expr {
                    if let Expr::Member { target, name, .. } = callee.as_ref() {
                        if name == "append" && args.len() == 1 {
                            if let Expr::Ident(sb_id, _) = target.as_ref() {
                                if sb_vars.contains(sb_id) {
                                    let arg_js = ctx.lower_expr(&args[0].value);
                                    out.push(format!("{sb_id} += {arg_js};"));
                                    continue;
                                }
                            }
                        }
                    }
                }
                if is_last {
                    let val_js = lower_sb_aware_return(expr, ctx, sb_vars);
                    out.push(format!("return {val_js};"));
                } else {
                    out.push(format!("{};", ctx.lower_expr(expr)));
                }
            }
        }
    }
    out
}

fn lower_sb_aware_return(
    expr: &Expr,
    ctx: &ExprLowerContext,
    sb_vars: &std::collections::BTreeSet<String>,
) -> String {
    if let Expr::Call { callee, args, .. } = expr {
        if args.is_empty() {
            if let Expr::Member { target, name, .. } = callee.as_ref() {
                if name == "toString" {
                    if let Expr::Ident(sb_id, _) = target.as_ref() {
                        if sb_vars.contains(sb_id) {
                            return sb_id.clone();
                        }
                    }
                }
            }
        }
    }
    ctx.lower_expr(expr)
}

pub fn try_desugar_loop_call_stmt(expr: &Expr) -> Option<Stmt> {
    let Expr::Call { callee, args, trailing_lambda: Some(tl), span, .. } = expr else {
        return None;
    };
    if let Expr::Ident(fn_name, _) = callee.as_ref() {
        if fn_name == "repeat" && args.len() == 1 {
            let (item_var, _) = crate::lower::repeaters::extract_lambda_item_and_index(tl, false);
            return Some(Stmt::For {
                vars: vec![item_var],
                iterable: Expr::Binary {
                    op: crate::ast::BinOp::RangeUntil,
                    left: Box::new(Expr::IntLit(0, *span)),
                    right: Box::new(args[0].value.clone()),
                    span: *span,
                },
                body: tl.body.clone(),
                span: *span,
            });
        }
    }
    if let Expr::Member { target, name, .. } = callee.as_ref() {
        if name == "forEach" && args.is_empty() {
            let vars = match tl.params.first() {
                Some(crate::ast::LambdaParam::Destructured(names)) if !names.is_empty() => {
                    names.clone()
                }
                _ => {
                    let (item_var, _) =
                        crate::lower::repeaters::extract_lambda_item_and_index(tl, false);
                    vec![item_var]
                }
            };
            return Some(Stmt::For {
                vars,
                iterable: (**target).clone(),
                body: tl.body.clone(),
                span: *span,
            });
        }
        if name == "forEachIndexed" && args.is_empty() {
            let (item_var, idx_opt) =
                crate::lower::repeaters::extract_lambda_item_and_index(tl, true);
            let idx_var = idx_opt.unwrap_or_else(|| "__idx".to_string());
            return Some(Stmt::For {
                vars: vec![idx_var, item_var],
                iterable: Expr::Call {
                    callee: Box::new(Expr::Member {
                        target: target.clone(),
                        null_safe: false,
                        name: "withIndex".to_string(),
                        span: *span,
                    }),
                    type_args: Vec::new(),
                    args: Vec::new(),
                    trailing_lambda: None,
                    span: *span,
                },
                body: tl.body.clone(),
                span: *span,
            });
        }
    }
    None
}

pub fn format_js_for_header(vars: &[String], iterable: &Expr, ctx: &ExprLowerContext) -> String {
    let v = vars.first().map(String::as_str).unwrap_or("i");
    match ctx.resolve_expr(iterable) {
        Expr::Member { target, name, .. } if name == "indices" => {
            let target_js = ctx.lower_expr(target);
            return format!("let {v} = 0; {v} < {target_js}.length; {v}++");
        }
        Expr::Binary { op: crate::ast::BinOp::Range, left, right, .. } => {
            let start = ctx.lower_expr(left);
            let end = ctx.lower_expr(right);
            return format!("let {v} = {start}; {v} <= {end}; {v}++");
        }
        Expr::Binary { op: crate::ast::BinOp::RangeUntil, left, right, .. } => {
            let start = ctx.lower_expr(left);
            let end = ctx.lower_expr(right);
            return format!("let {v} = {start}; {v} < {end}; {v}++");
        }
        Expr::Call { callee, args, .. } => {
            if let Expr::Member { target, name, .. } = callee.as_ref() {
                if name == "withIndex" && args.is_empty() && vars.len() >= 2 {
                    let target_js = ctx.lower_expr(target);
                    return format!("const [{}, {}] of {target_js}.entries()", vars[0], vars[1]);
                }
                if name == "downTo" && args.len() == 1 {
                    let start = ctx.lower_expr(target);
                    let end = ctx.lower_expr(&args[0].value);
                    return format!("let {v} = {start}; {v} >= {end}; {v}--");
                }
                if name == "step" && args.len() == 1 {
                    let step_js = ctx.lower_expr(&args[0].value);
                    match ctx.resolve_expr(target) {
                        Expr::Binary { op: crate::ast::BinOp::Range, left, right, .. } => {
                            let start = ctx.lower_expr(left);
                            let end = ctx.lower_expr(right);
                            return format!("let {v} = {start}; {v} <= {end}; {v} += {step_js}");
                        }
                        Expr::Binary { op: crate::ast::BinOp::RangeUntil, left, right, .. } => {
                            let start = ctx.lower_expr(left);
                            let end = ctx.lower_expr(right);
                            return format!("let {v} = {start}; {v} < {end}; {v} += {step_js}");
                        }
                        Expr::Call { callee: inner_c, args: inner_a, .. } => {
                            if let Expr::Member { target: dt_start, name: dt_name, .. } =
                                inner_c.as_ref()
                            {
                                if dt_name == "downTo" && inner_a.len() == 1 {
                                    let start = ctx.lower_expr(dt_start);
                                    let end = ctx.lower_expr(&inner_a[0].value);
                                    return format!(
                                        "let {v} = {start}; {v} >= {end}; {v} -= {step_js}"
                                    );
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        _ => {}
    }
    let lhs = if vars.len() >= 2 { format!("[{}]", vars.join(", ")) } else { v.to_string() };
    format!("const {lhs} of {}", ctx.lower_expr(iterable))
}

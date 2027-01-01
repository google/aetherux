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

//! An app's web host functions (`src/host_functions/web.ts` or
//! `src/host_functions/web/index.ts`, apps/aetherux/src/docs/host_functions.md)
//! compiled into the script the bundler ships as
//! `_aether/scripts/host_functions.<hash>.js`.
//!
//! When compiled with a [`FileResolver`]
//! ([`compile_web_host_functions_with_resolver`]), relative imports (including
//! explicit `.mjs` modules shared with Node tooling) inside the app's `src/`
//! root are resolved in topological post-order and bundled into one IIFE, each
//! dependency inside its own scoped wrapper so local names never collide and
//! diamond dependencies evaluate once. Bare specifiers (other than
//! `import type`), imports escaping `src/` (lexically or via symlink, `AE1061`),
//! and circular imports are refused. Named/default imports are snapshot-bound at
//! evaluation time; namespace imports (`import * as ns`) and re-exports read
//! through live getters.
//!
//! TypeScript is stripped from every module (refusing constructs with runtime
//! meaning such as `enum`, non-ambient `namespace`, parameter properties,
//! decorators, and JSX). The entry module's default export is assigned to a
//! local and each entry is registered with `Aether.host.register` when the
//! script runs. Single-file [`compile_web_host_functions`] remains available for
//! callers without a resolver and continues to refuse value imports.

use super::super::*;
use super::emit;
use super::fold::unwrap_wrappers;
use super::shapes::Shapes;
use crate::resolver::{
    confined_candidates, is_type_only_import, is_type_only_reexport, is_within,
    normalize_lexically, FileResolver,
};
use oxc_allocator::{TakeIn, Vec as ArenaVec};
use oxc_ast_visit::{walk, walk_mut, Visit, VisitMut};
use oxc_syntax::scope::ScopeFlags;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Registers every entry of the default export. `AetherPlugins.actions` is
/// installed when the runtime bundle evaluates, which (module scripts run in
/// document order) is before this script; `Aether.host` exists only after
/// boot. Registering before boot is fine: the registry is the runtime's
/// module state, and nothing can call a host function before boot.
fn render_install(prefix: &str) -> String {
    let default_local = format!("{prefix}host_functions");
    let host_var = format!("{prefix}host");
    let install_var = format!("{prefix}install");
    format!(
        "  var {host_var} = (window.AetherPlugins && window.AetherPlugins.actions &&\n\
         \x20     window.AetherPlugins.actions.host) || (window.Aether && window.Aether.host);\n\
         \x20 var {install_var} = function (h) {{\n\
         \x20   Object.keys({default_local} || {{}}).forEach(function (id) {{\n\
         \x20     var def = {default_local}[id];\n\
         \x20     if (!def || typeof def.run !== 'function') {{\n\
         \x20       console.warn('[Aether] host function ' + JSON.stringify(id) + ' has no run(); skipped.');\n\
         \x20       return;\n\
         \x20     }}\n\
         \x20     h.register(id, def.run, {{allowUntrusted: def.allowUntrusted === true}});\n\
         \x20   }});\n\
         \x20 }};\n\
         \x20 if ({host_var} && typeof {host_var}.register === 'function') {{\n\
         \x20   {install_var}({host_var});\n\
         \x20 }} else {{\n\
         \x20   window.addEventListener('aether:boot', function () {{\n\
         \x20     var h = window.AetherPlugins && window.AetherPlugins.actions &&\n\
         \x20         window.AetherPlugins.actions.host;\n\
         \x20     if (h) {install_var}(h);\n\
         \x20   }}, {{once: true}});\n\
         \x20 }}"
    )
}

/// Compiles the text of a single `src/host_functions/web.ts` (without resolving
/// value imports) to the script the page loads. Errors name the line of the
/// construct that cannot be shipped.
pub fn compile_web_host_functions(source: &str) -> Result<String, String> {
    compile_web_host_functions_inner(
        Path::new("host_functions/web.ts"),
        Path::new(""),
        Some(source),
        None,
    )
}

/// Compiles `entry_path` (typically `src/host_functions/web.ts` or
/// `src/host_functions/web/index.ts`) and all transitively imported relative
/// modules confined to `src_root` into a single IIFE script (loaded via
/// `<script type="module">`).
pub fn compile_web_host_functions_with_resolver(
    entry_path: &Path,
    src_root: &Path,
    resolver: &dyn FileResolver,
) -> Result<String, String> {
    compile_web_host_functions_inner(entry_path, src_root, None, Some(resolver))
}

pub(super) struct LoadedModule {
    pub(super) label: String,
    pub(super) source: String,
    pub(super) source_type: SourceType,
    pub(super) deps: HashMap<String, usize>,
}

/// Something in a module that can't be bundled. As a string, `<label> line
/// <n>: <message>`; a caller with a diagnostic sink uses the span.
pub(super) struct Refusal {
    label: String,
    line: usize,
    pub(super) span: Span,
    pub(super) message: String,
}

impl Refusal {
    fn new(label: &str, source: &str, span: Span, message: impl Into<String>) -> Self {
        Self {
            label: label.to_string(),
            line: line_of(source, span),
            span,
            message: message.into(),
        }
    }
}

impl From<Refusal> for String {
    fn from(r: Refusal) -> String {
        format!("{} line {}: {}", r.label, r.line, r.message)
    }
}

struct ModuleLoader<'a> {
    src_root: PathBuf,
    real_root: Option<PathBuf>,
    resolver: &'a dyn FileResolver,
    /// Finished dependency modules in topological post-order (dependencies first).
    helpers: Vec<LoadedModule>,
    /// Canonical (when available) or lexically normalized path -> index in `helpers`.
    visited: HashMap<PathBuf, usize>,
    /// Active DFS stack of `(module_key, label)` for cycle reporting.
    visiting: Vec<(PathBuf, String)>,
}

pub(super) fn module_label(path: &Path, src_root: &Path) -> String {
    let rel = path.strip_prefix(src_root).unwrap_or(path);
    rel.to_string_lossy().replace('\\', "/")
}

pub(super) fn is_relative_specifier(specifier: &str) -> bool {
    specifier == "."
        || specifier == ".."
        || specifier.starts_with("./")
        || specifier.starts_with("../")
}

pub(super) fn is_supported_host_ext(ext: &str) -> bool {
    matches!(ext, "ts" | "tsx" | "mts" | "js" | "jsx" | "mjs")
}

fn source_type_for_host_module(path: &Path, label: &str) -> Result<SourceType, String> {
    SourceType::from_path(path)
        .map(|st| st.with_module(true))
        .map_err(|e| format!("{label}: unsupported module type: {e}"))
}

fn line_of(source: &str, span: Span) -> usize {
    source[..span.start as usize].matches('\n').count() + 1
}

fn check_symlink_confined(
    real_root: Option<&Path>,
    real_path: Option<&Path>,
    src_root: &Path,
    context: &str,
) -> Result<(), String> {
    match (real_root, real_path) {
        (Some(rr), Some(rp)) if !is_within(rp, rr) => Err(format!(
            "{context}: AE1061: resolves via symlink outside the source root (`{}`)",
            src_root.display()
        )),
        (None, Some(_)) => Err(format!(
            "{context}: AE1061: cannot verify symlink confinement because the source root (`{}`) \
             could not be canonicalized",
            src_root.display()
        )),
        _ => Ok(()),
    }
}

fn collect_value_specifiers(
    source: &str,
    source_type: SourceType,
    label: &str,
    is_entry: bool,
) -> Result<Vec<(String, Span)>, String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, source_type).parse();
    if parsed.panicked || !parsed.diagnostics.is_empty() {
        let first = parsed.diagnostics.first().map(|e| e.to_string()).unwrap_or_default();
        return Err(format!("{label} does not parse: {first}"));
    }
    let mut specs = Vec::new();
    for stmt in &parsed.program.body {
        match stmt {
            Statement::ImportDeclaration(import) if !is_type_only_import(import) => {
                specs.push((import.source.value.as_str().to_string(), import.span));
            }
            Statement::ExportFromDeclaration(export_from)
                if !is_type_only_reexport(export_from) =>
            {
                if is_entry {
                    return Err(format!(
                        "{label} line {}: re-exports are not supported",
                        line_of(source, export_from.span)
                    ));
                }
                specs.push((export_from.source.value.as_str().to_string(), export_from.span));
            }
            Statement::ExportAllDeclaration(export_all) if !export_all.export_kind.is_type() => {
                if is_entry {
                    return Err(format!(
                        "{label} line {}: re-exports are not supported",
                        line_of(source, export_all.span)
                    ));
                }
                specs.push((export_all.source.value.as_str().to_string(), export_all.span));
            }
            _ => {}
        }
    }
    Ok(specs)
}

impl ModuleLoader<'_> {
    fn resolve_and_load(
        &mut self,
        importer_path: &Path,
        importer_label: &str,
        importer_source: &str,
        specifier: &str,
        span: Span,
    ) -> Result<usize, String> {
        let line = line_of(importer_source, span);
        if !is_relative_specifier(specifier) {
            return Err(format!(
                "{importer_label} line {line}: bare or non-relative import `{specifier}` is not \
                 supported; use a relative path inside `src/` (or `import type` for type-only \
                 imports such as `aether/host`)"
            ));
        }
        let parent_dir = importer_path.parent().unwrap_or_else(|| Path::new(""));
        let requested = normalize_lexically(&parent_dir.join(specifier));
        if !is_within(&requested, &self.src_root) {
            return Err(format!(
                "{importer_label} line {line}: AE1061: import `{specifier}` resolves outside the \
                 source root (`{}`)",
                self.src_root.display()
            ));
        }
        let candidates = if requested.extension().is_some() {
            let ext = requested.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !is_supported_host_ext(ext) {
                return Err(format!(
                    "{importer_label} line {line}: unsupported import extension for `{specifier}`; \
                     only `.ts`, `.tsx`, `.mts`, `.js`, `.jsx`, and `.mjs` modules are supported"
                ));
            }
            vec![requested]
        } else {
            let cands = confined_candidates(&requested, &self.src_root);
            if cands.is_empty() {
                return Err(format!(
                    "{importer_label} line {line}: AE1061: import `{specifier}` resolves outside \
                     the source root (`{}`)",
                    self.src_root.display()
                ));
            }
            cands
        };

        let mut last_other_err: Option<(PathBuf, std::io::Error)> = None;
        for cand in candidates {
            let real_cand = self.resolver.canonical_path(&cand);
            check_symlink_confined(
                self.real_root.as_deref(),
                real_cand.as_deref(),
                &self.src_root,
                &format!("{importer_label} line {line}: import `{specifier}`"),
            )?;
            let key = real_cand.unwrap_or_else(|| cand.clone());
            if let Some(&idx) = self.visited.get(&key) {
                return Ok(idx);
            }
            if let Some(pos) = self.visiting.iter().position(|(k, _)| k == &key) {
                let mut chain: Vec<&str> =
                    self.visiting[pos..].iter().map(|(_, lbl)| lbl.as_str()).collect();
                chain.push(self.visiting[pos].1.as_str());
                return Err(format!(
                    "{importer_label} line {line}: circular import detected: {}",
                    chain.join(" -> ")
                ));
            }
            match self.resolver.read_to_string(&cand) {
                Ok(source) => {
                    let label = module_label(&cand, &self.src_root);
                    let source_type = source_type_for_host_module(&cand, &label)?;
                    self.visiting.push((key.clone(), label.clone()));
                    let loaded = self.load_deps(&cand, &label, &source, source_type, false);
                    self.visiting.pop();
                    let deps = loaded?;
                    let idx = self.helpers.len();
                    self.helpers.push(LoadedModule { label, source, source_type, deps });
                    self.visited.insert(key, idx);
                    return Ok(idx);
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                Err(err) => {
                    last_other_err = Some((cand, err));
                }
            }
        }
        if let Some((cand, err)) = last_other_err {
            return Err(format!(
                "{importer_label} line {line}: failed to read import `{specifier}` ({}): {err}",
                module_label(&cand, &self.src_root)
            ));
        }
        Err(format!(
            "{importer_label} line {line}: cannot resolve import `{specifier}` inside `src/`"
        ))
    }

    fn load_deps(
        &mut self,
        path: &Path,
        label: &str,
        source: &str,
        source_type: SourceType,
        is_entry: bool,
    ) -> Result<HashMap<String, usize>, String> {
        let specs = collect_value_specifiers(source, source_type, label, is_entry)?;
        let mut deps = HashMap::new();
        for (specifier, span) in specs {
            if deps.contains_key(&specifier) {
                continue;
            }
            let idx = self.resolve_and_load(path, label, source, &specifier, span)?;
            deps.insert(specifier, idx);
        }
        Ok(deps)
    }
}

pub(super) fn choose_prefix(sources: &[&str]) -> String {
    let mut prefix = "__ae_".to_string();
    while sources.iter().any(|s| s.contains(&prefix)) {
        prefix.push('_');
    }
    prefix
}

fn check_unsupported_ts_declaration(
    decl: &Declaration<'_>,
    label: &str,
    source: &str,
) -> Result<(), Refusal> {
    let (span, what) = match decl {
        Declaration::TSEnumDeclaration(e) if !e.declare => (e.span, "`enum`"),
        Declaration::TSNamespaceDeclaration(n) if !n.declare => (n.span, "`namespace`"),
        Declaration::TSGlobalDeclaration(g) if !g.declare => (g.span, "`global`"),
        Declaration::TSExternalModuleDeclaration(m) if !m.declare => (m.span, "`module`"),
        Declaration::TSImportEqualsDeclaration(d) => (d.span, "`import =`"),
        _ => return Ok(()),
    };
    Err(Refusal::new(label, source, span, format!("{what} is not supported")))
}

pub(super) fn collect_binding_names(pattern: &BindingPattern<'_>, out: &mut Vec<String>) {
    match pattern {
        BindingPattern::BindingIdentifier(id) => out.push(id.name.as_str().to_string()),
        BindingPattern::ObjectPattern(obj) => {
            for prop in &obj.properties {
                collect_binding_names(&prop.value, out);
            }
            if let Some(rest) = &obj.rest {
                collect_binding_names(&rest.argument, out);
            }
        }
        BindingPattern::ArrayPattern(arr) => {
            for elem in arr.elements.iter().flatten() {
                collect_binding_names(elem, out);
            }
            if let Some(rest) = &arr.rest {
                collect_binding_names(&rest.argument, out);
            }
        }
        BindingPattern::AssignmentPattern(assign) => {
            collect_binding_names(&assign.left, out);
        }
    }
}

enum ExportTarget {
    Local(String),
    Member { dep_idx: usize, name: String },
    Namespace(usize),
}

fn define_export_getter<'a>(
    sh: Shapes<'a>,
    exports_var: &str,
    key_expr: Expression<'a>,
    value_expr: Expression<'a>,
) -> Statement<'a> {
    let enum_prop = ObjectPropertyKind::new_object_property(
        SPAN,
        PropertyKind::Init,
        PropertyKey::new_static_identifier(SPAN, sh.text("enumerable"), &sh),
        sh.bool_lit(true),
        false,
        false,
        false,
        &sh,
    );
    let get_prop = ObjectPropertyKind::new_object_property(
        SPAN,
        PropertyKind::Init,
        PropertyKey::new_static_identifier(SPAN, sh.text("get"), &sh),
        sh.arrow_expr(std::iter::empty::<&str>(), value_expr),
        false,
        false,
        false,
        &sh,
    );
    let desc = Expression::new_object_expression(SPAN, sh.vec_from([enum_prop, get_prop]), &sh);
    let define = sh.member(sh.ident("Object"), "defineProperty", false);
    sh.expr_stmt(sh.call(define, [sh.ident(exports_var), key_expr, desc], false))
}

fn append_import_bindings<'a>(
    sh: Shapes<'a>,
    import: &ImportDeclaration<'a>,
    deps: &HashMap<String, usize>,
    prefix: &str,
    preamble: &mut ArenaVec<'a, Statement<'a>>,
) {
    let dep_idx = deps[import.source.value.as_str()];
    let dep_var = format!("{prefix}m{dep_idx}");
    let Some(specs) = &import.specifiers else {
        return;
    };
    for spec in specs {
        match spec {
            ImportDeclarationSpecifier::ImportSpecifier(s) => {
                if s.import_kind.is_type() {
                    continue;
                }
                let imported = s.imported.name().as_str();
                let local = s.local.name.as_str();
                preamble.push(sh.const_named(local, sh.member(sh.ident(&dep_var), imported, false)));
            }
            ImportDeclarationSpecifier::ImportDefaultSpecifier(s) => {
                let local = s.local.name.as_str();
                preamble
                    .push(sh.const_named(local, sh.member(sh.ident(&dep_var), "default", false)));
            }
            ImportDeclarationSpecifier::ImportNamespaceSpecifier(s) => {
                let local = s.local.name.as_str();
                preamble.push(sh.const_named(local, sh.ident(&dep_var)));
            }
        }
    }
}

pub(super) fn emit_helper_module(module: &LoadedModule, prefix: &str) -> Result<String, Refusal> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, &module.source, module.source_type).parse();
    if parsed.panicked || !parsed.diagnostics.is_empty() {
        let first = parsed.diagnostics.first().map(|e| e.to_string()).unwrap_or_default();
        return Err(Refusal::new(
            &module.label,
            &module.source,
            Span::empty(0),
            format!("does not parse: {first}"),
        ));
    }
    let sh = Shapes::new(&allocator);
    let mut program = parsed.program;
    let label = module.label.as_str();
    let source = module.source.as_str();
    let default_local = format!("{prefix}default");
    let exports_var = format!("{prefix}exports");
    let key_var = format!("{prefix}k");

    let mut preamble = sh.vec();
    let mut body = sh.vec();
    let mut needs_default_var = false;
    let mut explicit_exports: Vec<(String, ExportTarget)> = Vec::new();
    let mut seen_exports: HashSet<String> = HashSet::new();
    let mut star_reexports: Vec<usize> = Vec::new();

    let mut record_export =
        |exported: String, target: ExportTarget, span: Span| -> Result<(), Refusal> {
            if !seen_exports.insert(exported.clone()) {
                let message = if exported == "default" {
                    "two default exports".to_string()
                } else {
                    format!("duplicate export `{exported}`")
                };
                return Err(Refusal::new(label, source, span, message));
            }
            explicit_exports.push((exported, target));
            Ok(())
        };

    for stmt in program.body.take_in(&&allocator) {
        let stmt_span = stmt.span();
        match stmt {
            Statement::ImportDeclaration(import) => {
                if is_type_only_import(&import) {
                    continue;
                }
                append_import_bindings(sh, &import, &module.deps, prefix, &mut preamble);
            }
            Statement::ExportDefaultDeclaration(decl) => {
                let span = decl.span;
                match decl.unbox().declaration {
                    ExportDefaultDeclarationKind::TSInterfaceDeclaration(_) => {}
                    ExportDefaultDeclarationKind::FunctionDeclaration(mut func) => {
                        if func.body.is_none() || func.declare {
                            continue;
                        }
                        let local = if let Some(id) = &func.id {
                            id.name.as_str().to_string()
                        } else {
                            func.id = Some(BindingIdentifier::new(
                                SPAN,
                                sh.text(&default_local),
                                &sh,
                            ));
                            default_local.clone()
                        };
                        record_export("default".to_string(), ExportTarget::Local(local), span)?;
                        body.push(Statement::FunctionDeclaration(func));
                    }
                    ExportDefaultDeclarationKind::ClassDeclaration(mut class) => {
                        if class.declare {
                            continue;
                        }
                        let local = if let Some(id) = &class.id {
                            id.name.as_str().to_string()
                        } else {
                            class.id = Some(BindingIdentifier::new(
                                SPAN,
                                sh.text(&default_local),
                                &sh,
                            ));
                            default_local.clone()
                        };
                        record_export("default".to_string(), ExportTarget::Local(local), span)?;
                        body.push(Statement::ClassDeclaration(class));
                    }
                    other => {
                        let mut value = other.into_expression();
                        unwrap_wrappers(&mut value);
                        needs_default_var = true;
                        record_export(
                            "default".to_string(),
                            ExportTarget::Local(default_local.clone()),
                            span,
                        )?;
                        body.push(Statement::new_expression_statement(
                            span,
                            sh.assign_named(&default_local, value),
                            &sh,
                        ));
                    }
                }
            }
            Statement::ExportDeclaration(decl) => {
                let inner = decl.unbox().declaration;
                check_unsupported_ts_declaration(&inner, label, source)?;
                match inner {
                    Declaration::VariableDeclaration(v) if v.declare => continue,
                    Declaration::VariableDeclaration(v) => {
                        for declarator in &v.declarations {
                            let mut names = Vec::new();
                            collect_binding_names(&declarator.id, &mut names);
                            for name in names {
                                record_export(
                                    name.clone(),
                                    ExportTarget::Local(name),
                                    stmt_span,
                                )?;
                            }
                        }
                        body.push(Statement::VariableDeclaration(v));
                    }
                    Declaration::FunctionDeclaration(f) if f.declare || f.body.is_none() => {
                        continue;
                    }
                    Declaration::FunctionDeclaration(f) => {
                        if let Some(id) = &f.id {
                            let name = id.name.as_str().to_string();
                            record_export(name.clone(), ExportTarget::Local(name), stmt_span)?;
                        }
                        body.push(Statement::FunctionDeclaration(f));
                    }
                    Declaration::ClassDeclaration(c) if c.declare => continue,
                    Declaration::ClassDeclaration(c) => {
                        if let Some(id) = &c.id {
                            let name = id.name.as_str().to_string();
                            record_export(name.clone(), ExportTarget::Local(name), stmt_span)?;
                        }
                        body.push(Statement::ClassDeclaration(c));
                    }
                    _ => continue,
                }
            }
            Statement::ExportNamedDeclaration(decl) => {
                if decl.export_kind.is_type() {
                    continue;
                }
                for spec in &decl.specifiers {
                    if spec.export_kind.is_type() {
                        continue;
                    }
                    let local = spec.local.name().as_str().to_string();
                    let exported = spec.exported.name().as_str().to_string();
                    record_export(exported, ExportTarget::Local(local), spec.span)?;
                }
            }
            Statement::ExportFromDeclaration(decl) => {
                if is_type_only_reexport(&decl) {
                    continue;
                }
                let dep_idx = module.deps[decl.source.value.as_str()];
                for spec in &decl.specifiers {
                    if spec.export_kind.is_type() {
                        continue;
                    }
                    let imported = spec.local.name().as_str().to_string();
                    let exported = spec.exported.name().as_str().to_string();
                    record_export(
                        exported,
                        ExportTarget::Member { dep_idx, name: imported },
                        spec.span,
                    )?;
                }
            }
            Statement::ExportAllDeclaration(decl) => {
                if decl.export_kind.is_type() {
                    continue;
                }
                let dep_idx = module.deps[decl.source.value.as_str()];
                if let Some(exported) = &decl.exported {
                    let name = exported.name().as_str().to_string();
                    record_export(name, ExportTarget::Namespace(dep_idx), decl.span)?;
                } else if !star_reexports.contains(&dep_idx) {
                    star_reexports.push(dep_idx);
                }
            }
            Statement::TSExportAssignment(_) => {
                return Err(Refusal::new(
                    label,
                    source,
                    stmt_span,
                    "`export =` is not supported",
                ));
            }
            other => body.push(other),
        }
    }

    let mut strip = StripTypes { error: None, source, label };
    strip.visit_statements(&mut body);
    if let Some(err) = strip.error {
        return Err(err);
    }
    check_host_module_body(&body, source, label)?;

    let mut final_body = sh.vec();
    if needs_default_var {
        final_body.push(sh.let_uninit(&default_local));
    }
    final_body.extend(preamble);
    final_body.extend(body);

    final_body.push(sh.const_named(&exports_var, sh.object_of_bindings(std::iter::empty::<&str>())));
    for (exported, target) in explicit_exports {
        let value_expr = match target {
            ExportTarget::Local(local) => sh.ident(&local),
            ExportTarget::Member { dep_idx, name } => {
                sh.member(sh.ident(&format!("{prefix}m{dep_idx}")), &name, false)
            }
            ExportTarget::Namespace(dep_idx) => sh.ident(&format!("{prefix}m{dep_idx}")),
        };
        final_body.push(define_export_getter(sh, &exports_var, sh.str_lit(&exported), value_expr));
    }
    for dep_idx in star_reexports {
        let dep_var = format!("{prefix}m{dep_idx}");
        let has_own = sh.member(
            sh.member(sh.member(sh.ident("Object"), "prototype", false), "hasOwnProperty", false),
            "call",
            false,
        );
        let not_own = Expression::new_unary_expression(
            SPAN,
            UnaryOperator::LogicalNot,
            sh.call(has_own, [sh.ident(&exports_var), sh.ident(&key_var)], false),
            &sh,
        );
        let not_default =
            sh.binary(sh.ident(&key_var), BinaryOperator::StrictInequality, sh.str_lit("default"));
        let cond = sh.logical(not_default, LogicalOperator::And, not_own);
        let dep_lookup = Expression::new_computed_member_expression(
            SPAN,
            sh.ident(&dep_var),
            sh.ident(&key_var),
            false,
            &sh,
        );
        let def_stmt = define_export_getter(sh, &exports_var, sh.ident(&key_var), dep_lookup);
        let cb_body = sh.vec_from([sh.if_stmt(cond, sh.block(sh.vec_from([def_stmt])))]);
        let cb_params = FormalParameters::boxed(
            SPAN,
            FormalParameterKind::ArrowFormalParameters,
            sh.vec_from([sh.param(&key_var)]),
            None,
            &sh,
        );
        let cb = Expression::new_arrow_function_expression(
            SPAN,
            false,
            None,
            cb_params,
            None,
            ArrowFunctionBody::FunctionBody(FunctionBody::boxed(
                SPAN,
                sh.vec::<Directive<'_>>(),
                cb_body,
                &sh,
            )),
            &sh,
        );
        let keys_call =
            sh.call(sh.member(sh.ident("Object"), "keys", false), [sh.ident(&dep_var)], false);
        final_body.push(sh.expr_stmt(sh.call(sh.member(keys_call, "forEach", false), [cb], false)));
    }
    final_body.push(sh.return_stmt(sh.ident(&exports_var)));

    Ok(emit::program_text(sh, final_body, 2))
}

fn emit_entry_module(
    source: &str,
    source_type: SourceType,
    label: &str,
    deps: Option<&HashMap<String, usize>>,
    prefix: &str,
) -> Result<String, String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, source_type).parse();
    if parsed.panicked || !parsed.diagnostics.is_empty() {
        let first = parsed.diagnostics.first().map(|e| e.to_string()).unwrap_or_default();
        return Err(format!("{label} does not parse: {first}"));
    }
    let sh = Shapes::new(&allocator);
    let mut program = parsed.program;
    let default_local = format!("{prefix}host_functions");

    let mut preamble = sh.vec();
    let mut body = sh.vec();
    let mut saw_default = false;
    for stmt in program.body.take_in(&&allocator) {
        let stmt_span = stmt.span();
        match stmt {
            Statement::ImportDeclaration(import) => {
                if is_type_only_import(&import) {
                    continue;
                }
                let Some(dep_map) = deps else {
                    return Err(format!(
                        "{label} line {}: only `import type` is supported; the \
                         file is shipped on its own, so put helpers in the file itself",
                        line_of(source, import.span)
                    ));
                };
                append_import_bindings(sh, &import, dep_map, prefix, &mut preamble);
            }
            Statement::ExportDefaultDeclaration(decl) => {
                if saw_default {
                    return Err(format!("{label} has two default exports"));
                }
                saw_default = true;
                let span = decl.span;
                let decl = decl.unbox();
                let Some(mut value) = decl
                    .declaration
                    .as_expression()
                    .is_some()
                    .then(|| decl.declaration.into_expression())
                else {
                    return Err(format!(
                        "{label} line {}: the default export must be an object \
                         of host functions (`export default {{...}} satisfies HostFunctions`)",
                        line_of(source, span)
                    ));
                };
                unwrap_wrappers(&mut value);
                body.push(Statement::new_expression_statement(
                    span,
                    sh.assign_named(&default_local, value),
                    &sh,
                ));
            }
            Statement::ExportNamedDeclaration(decl)
                if decl.export_kind.is_type()
                    || (!decl.specifiers.is_empty()
                        && decl.specifiers.iter().all(|s| s.export_kind.is_type())) => {}
            Statement::ExportDeclaration(decl)
                if decl.declaration.is_typescript_syntax()
                    && !matches!(
                        &decl.declaration,
                        Declaration::ClassDeclaration(c) if !c.declare
                    ) =>
            {
                check_unsupported_ts_declaration(&decl.declaration, label, source)?;
            }
            Statement::ExportDeclaration(_) | Statement::ExportNamedDeclaration(_) => {
                return Err(format!(
                    "{label} line {}: only the default export is used; drop \
                     `export` from other declarations",
                    line_of(source, stmt_span)
                ));
            }
            Statement::ExportFromDeclaration(decl) if is_type_only_reexport(&decl) => {}
            Statement::ExportAllDeclaration(decl) if decl.export_kind.is_type() => {}
            Statement::ExportAllDeclaration(_)
            | Statement::ExportFromDeclaration(_)
            | Statement::TSExportAssignment(_) => {
                return Err(format!(
                    "{label} line {}: re-exports are not supported",
                    line_of(source, stmt_span)
                ));
            }
            other => body.push(other),
        }
    }
    if !saw_default {
        return Err(format!(
            "{label} has no default export; export an object of host functions"
        ));
    }

    let mut strip = StripTypes { error: None, source, label };
    strip.visit_statements(&mut body);
    if let Some(err) = strip.error {
        return Err(err.into());
    }
    check_host_module_body(&body, source, label)?;
    preamble.extend(body);
    Ok(emit::program_text(sh, preamble, 1))
}

fn compile_web_host_functions_inner(
    entry_path: &Path,
    src_root: &Path,
    inline_source: Option<&str>,
    resolver: Option<&dyn FileResolver>,
) -> Result<String, String> {
    let norm_root = normalize_lexically(src_root);
    let norm_entry = normalize_lexically(entry_path);
    let entry_label = module_label(&norm_entry, &norm_root);

    let (owned_source, source_type, helpers, entry_deps) = if let Some(res) = resolver {
        if !is_within(&norm_entry, &norm_root) {
            return Err(format!(
                "{entry_label}: AE1061: host functions entry resolves outside the source root \
                 (`{}`)",
                norm_root.display()
            ));
        }
        let canonical_root_probe =
            if norm_root.as_os_str().is_empty() { Path::new(".") } else { &norm_root };
        let real_root = res.canonical_path(canonical_root_probe);
        let real_entry = res.canonical_path(&norm_entry);
        check_symlink_confined(
            real_root.as_deref(),
            real_entry.as_deref(),
            &norm_root,
            &entry_label,
        )?;
        let source = res
            .read_to_string(&norm_entry)
            .map_err(|e| format!("failed to read {entry_label}: {e}"))?;
        let st = source_type_for_host_module(&norm_entry, &entry_label)?;
        let entry_key = real_entry.unwrap_or_else(|| norm_entry.clone());
        let mut loader = ModuleLoader {
            src_root: norm_root.clone(),
            real_root,
            resolver: res,
            helpers: Vec::new(),
            visited: HashMap::new(),
            visiting: vec![(entry_key, entry_label.clone())],
        };
        let deps = loader.load_deps(&norm_entry, &entry_label, &source, st, true)?;
        (Some(source), st, loader.helpers, Some(deps))
    } else {
        (None, SourceType::ts(), Vec::new(), None)
    };

    let entry_source = owned_source.as_deref().or(inline_source).unwrap_or("");
    let mut all_sources: Vec<&str> = helpers.iter().map(|m| m.source.as_str()).collect();
    all_sources.push(entry_source);
    let prefix = choose_prefix(&all_sources);

    let mut helpers_js = String::new();
    for (idx, helper) in helpers.iter().enumerate() {
        let body_js = emit_helper_module(helper, &prefix)?;
        helpers_js.push_str(&format!(
            "  var {prefix}m{idx} = (function () {{\n{body_js}\n  }})();\n"
        ));
    }
    let entry_js =
        emit_entry_module(entry_source, source_type, &entry_label, entry_deps.as_ref(), &prefix)?;
    let header_source = if entry_label.starts_with("src/") {
        entry_label
    } else {
        format!("src/{entry_label}")
    };
    let default_local = format!("{prefix}host_functions");
    let install = render_install(&prefix);
    Ok(format!(
        "// Generated from {header_source} by the Aether bundler.\n\
         (function () {{\n  'use strict';\n  var {default_local};\n{helpers_js}{entry_js}\n{install}\n}})();\n"
    ))
}

/// Compiles a custom web plugin (`web.custom_plugins` in `aether_app_config.json`)
/// from TypeScript or JavaScript source into a standalone ES module shipped under
/// `dist/<sdk_dir>/plugins/<stem>.js` and `dist/<sdk_dir>/plugins/<stem>.<hash>.js`.
pub fn compile_web_custom_plugin(source: &str, label: &str) -> Result<String, String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::ts()).parse();
    if parsed.panicked || !parsed.diagnostics.is_empty() {
        let first = parsed.diagnostics.first().map(|e| e.to_string()).unwrap_or_default();
        return Err(format!("{label} does not parse: {first}"));
    }
    let sh = Shapes::new(&allocator);
    let mut program = parsed.program;
    let line_of = |span: Span| source[..span.start as usize].matches('\n').count() + 1;

    let mut body = sh.vec();
    let mut register_plugin_aliases: Vec<String> = Vec::new();
    for stmt in program.body.take_in(&&allocator) {
        match stmt {
            Statement::ImportDeclaration(mut import) => {
                if import.import_kind.is_type() {
                    continue;
                }
                let src = import.source.value.as_str();
                let is_runtime_import = src == "aether"
                    || src == "/_aether/scripts/aether.js"
                    || src == "aether/plugins/common"
                    || src.ends_with("/aether.js");
                if is_runtime_import {
                    if let Some(specs) = &import.specifiers {
                        for spec in specs {
                            match spec {
                                ImportDeclarationSpecifier::ImportSpecifier(s)
                                    if s.import_kind.is_type() => {}
                                ImportDeclarationSpecifier::ImportSpecifier(s)
                                    if matches!(
                                        s.imported.name().as_str(),
                                        "PluginContext" | "AetherPlugin"
                                    ) => {}
                                ImportDeclarationSpecifier::ImportSpecifier(s)
                                    if s.imported.name().as_str() == "registerPlugin" =>
                                {
                                    let local = s.local.name.as_str().to_string();
                                    if !register_plugin_aliases.contains(&local) {
                                        register_plugin_aliases.push(local);
                                    }
                                }
                                _ => {
                                    return Err(format!(
                                        "{label} line {}: only `registerPlugin` (and type imports such as `PluginContext`) can be imported from `{src}`",
                                        line_of(import.span)
                                    ));
                                }
                            }
                        }
                    }
                    continue;
                }
                if let Some(specs) = &mut import.specifiers {
                    if !specs.is_empty() {
                        specs.retain(|s| {
                            !matches!(
                                s,
                                ImportDeclarationSpecifier::ImportSpecifier(sp)
                                    if sp.import_kind.is_type()
                            )
                        });
                        if specs.is_empty() {
                            continue;
                        }
                    }
                }
                body.push(Statement::ImportDeclaration(import));
            }
            Statement::ExportNamedDeclaration(mut decl) => {
                if decl.export_kind.is_type() {
                    continue;
                }
                decl.specifiers.retain(|s| !s.export_kind.is_type());
                if !decl.specifiers.is_empty() {
                    body.push(Statement::ExportNamedDeclaration(decl));
                }
            }
            Statement::ExportDeclaration(decl) => {
                match &decl.declaration {
                    Declaration::TSEnumDeclaration(e) if !e.declare => {
                        return Err(format!(
                            "{label} line {}: `enum` is not supported",
                            line_of(e.span)
                        ));
                    }
                    Declaration::TSNamespaceDeclaration(n) if !n.declare => {
                        return Err(format!(
                            "{label} line {}: `namespace` is not supported",
                            line_of(n.span)
                        ));
                    }
                    d if d.is_typescript_syntax() => continue,
                    _ => {}
                }
                body.push(Statement::ExportDeclaration(decl));
            }
            Statement::TSExportAssignment(d) => {
                return Err(format!(
                    "{label} line {}: `export =` is not supported",
                    line_of(d.span)
                ));
            }
            other => body.push(other),
        }
    }

    let mut strip = StripTypes { error: None, source, label };
    strip.visit_statements(&mut body);
    if let Some(err) = strip.error {
        return Err(err.into());
    }
    let text = emit::program_text(sh, body, 0);
    let mut out = format!("// Generated from {label} by the Aether bundler.\n");
    for alias in &register_plugin_aliases {
        out.push_str(&format!(
            "function {alias}(name, instance) {{\n\
             \x20 if (typeof window !== 'undefined') {{\n\
             \x20   window.AetherPlugins = window.AetherPlugins || {{}};\n\
             \x20   window.AetherPlugins[name] = instance;\n\
             \x20   if (window.Aether && typeof window.Aether.registerPlugin === 'function') {{\n\
             \x20     window.Aether.registerPlugin(name, instance);\n\
             \x20   }}\n\
             \x20 }}\n\
             }}\n"
        ));
    }
    if !text.is_empty() {
        out.push_str(&text);
        out.push('\n');
    }
    Ok(out)
}

/// Strips TypeScript from a self-contained module body, refusing what has
/// run-time meaning a strip cannot keep (`enum`, a `namespace` with code,
/// parameter properties).
struct StripTypes<'s> {
    error: Option<Refusal>,
    source: &'s str,
    label: &'s str,
}

impl StripTypes<'_> {
    fn refuse(&mut self, span: Span, what: &str) {
        if self.error.is_none() {
            self.error = Some(Refusal::new(
                self.label,
                self.source,
                span,
                format!("{what} is not supported"),
            ));
        }
    }
}

impl<'a> VisitMut<'a> for StripTypes<'_> {
    fn visit_statements(&mut self, stmts: &mut ArenaVec<'a, Statement<'a>>) {
        for stmt in stmts.iter() {
            match stmt {
                Statement::TSEnumDeclaration(e) if !e.declare => self.refuse(e.span, "`enum`"),
                Statement::TSNamespaceDeclaration(n) if !n.declare => {
                    self.refuse(n.span, "`namespace`")
                }
                Statement::TSGlobalDeclaration(g) if !g.declare => self.refuse(g.span, "`global`"),
                Statement::TSExternalModuleDeclaration(m) if !m.declare => {
                    self.refuse(m.span, "`module`")
                }
                Statement::TSImportEqualsDeclaration(d) => self.refuse(d.span, "`import =`"),
                Statement::TSExportAssignment(d) => self.refuse(d.span, "`export =`"),
                _ => {}
            }
        }
        stmts.retain(|stmt| match stmt {
            Statement::TSTypeAliasDeclaration(_)
            | Statement::TSInterfaceDeclaration(_)
            | Statement::TSEnumDeclaration(_)
            | Statement::TSNamespaceDeclaration(_)
            | Statement::TSGlobalDeclaration(_)
            | Statement::TSExternalModuleDeclaration(_)
            | Statement::TSNamespaceExportDeclaration(_) => false,
            Statement::VariableDeclaration(d) => !d.declare,
            Statement::FunctionDeclaration(f) => f.body.is_some() && !f.declare,
            Statement::ClassDeclaration(c) => !c.declare,
            _ => true,
        });
        walk_mut::walk_statements(self, stmts);
    }

    fn visit_expression(&mut self, expr: &mut Expression<'a>) {
        unwrap_wrappers(expr);
        walk_mut::walk_expression(self, expr);
    }

    fn visit_call_expression(&mut self, call: &mut CallExpression<'a>) {
        call.type_arguments = None;
        walk_mut::walk_call_expression(self, call);
    }

    fn visit_new_expression(&mut self, new: &mut NewExpression<'a>) {
        new.type_arguments = None;
        walk_mut::walk_new_expression(self, new);
    }

    fn visit_tagged_template_expression(&mut self, tagged: &mut TaggedTemplateExpression<'a>) {
        tagged.type_arguments = None;
        walk_mut::walk_tagged_template_expression(self, tagged);
    }

    fn visit_simple_assignment_target(&mut self, target: &mut SimpleAssignmentTarget<'a>) {
        if matches!(
            target,
            SimpleAssignmentTarget::TSAsExpression(_)
                | SimpleAssignmentTarget::TSSatisfiesExpression(_)
                | SimpleAssignmentTarget::TSNonNullExpression(_)
                | SimpleAssignmentTarget::TSTypeAssertion(_)
        ) {
            self.refuse(target.span(), "a type assertion on an assignment target");
            return;
        }
        walk_mut::walk_simple_assignment_target(self, target);
    }

    fn visit_function(&mut self, func: &mut Function<'a>, flags: ScopeFlags) {
        func.type_parameters = None;
        func.return_type = None;
        func.this_param = None;
        func.declare = false;
        walk_mut::walk_function(self, func, flags);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &mut ArrowFunctionExpression<'a>) {
        arrow.type_parameters = None;
        arrow.return_type = None;
        walk_mut::walk_arrow_function_expression(self, arrow);
    }

    fn visit_formal_parameter(&mut self, param: &mut FormalParameter<'a>) {
        if param.accessibility.is_some() || param.readonly || param.r#override {
            self.refuse(param.span, "a constructor parameter property");
        }
        param.type_annotation = None;
        param.optional = false;
        param.decorators.clear();
        walk_mut::walk_formal_parameter(self, param);
    }

    fn visit_formal_parameter_rest(&mut self, rest: &mut FormalParameterRest<'a>) {
        rest.type_annotation = None;
        rest.decorators.clear();
        walk_mut::walk_formal_parameter_rest(self, rest);
    }

    fn visit_variable_declarator(&mut self, declarator: &mut VariableDeclarator<'a>) {
        declarator.type_annotation = None;
        declarator.definite = false;
        walk_mut::walk_variable_declarator(self, declarator);
    }

    fn visit_catch_parameter(&mut self, param: &mut CatchParameter<'a>) {
        param.type_annotation = None;
        walk_mut::walk_catch_parameter(self, param);
    }

    fn visit_class(&mut self, class: &mut Class<'a>) {
        if !class.decorators.is_empty() {
            self.refuse(class.span, "a class decorator");
        }
        class.type_parameters = None;
        class.implements.clear();
        class.r#abstract = false;
        class.declare = false;
        if let Some(heritage) = &mut class.heritage {
            heritage.type_arguments = None;
        }
        walk_mut::walk_class(self, class);
    }

    fn visit_class_body(&mut self, body: &mut ClassBody<'a>) {
        body.body.retain(|element| match element {
            ClassElement::TSIndexSignature(_) => false,
            ClassElement::MethodDefinition(method) => method.value.body.is_some(),
            ClassElement::PropertyDefinition(property) => !property.declare,
            _ => true,
        });
        walk_mut::walk_class_body(self, body);
    }

    fn visit_method_definition(&mut self, method: &mut MethodDefinition<'a>) {
        if !method.decorators.is_empty() {
            self.refuse(method.span, "a method decorator");
        }
        method.accessibility = None;
        method.r#override = false;
        method.optional = false;
        walk_mut::walk_method_definition(self, method);
    }

    fn visit_property_definition(&mut self, property: &mut PropertyDefinition<'a>) {
        if !property.decorators.is_empty() {
            self.refuse(property.span, "a property decorator");
        }
        property.type_annotation = None;
        property.declare = false;
        property.r#override = false;
        property.optional = false;
        property.definite = false;
        property.readonly = false;
        property.accessibility = None;
        walk_mut::walk_property_definition(self, property);
    }

    fn visit_accessor_property(&mut self, property: &mut AccessorProperty<'a>) {
        if !property.decorators.is_empty() {
            self.refuse(property.span, "an accessor decorator");
        }
        property.type_annotation = None;
        property.r#override = false;
        property.definite = false;
        property.accessibility = None;
        walk_mut::walk_accessor_property(self, property);
    }

    fn visit_jsx_element(&mut self, elem: &mut JSXElement<'a>) {
        self.refuse(elem.span, "JSX syntax");
    }

    fn visit_jsx_fragment(&mut self, frag: &mut JSXFragment<'a>) {
        self.refuse(frag.span, "JSX syntax");
    }
}

/// Rejects constructs that cannot execute accurately inside a bundled
/// synchronous IIFE script: top-level `await` / `for await`, dynamic
/// `import()`, and `import.meta`.
struct HostModuleChecks<'s> {
    error: Option<Refusal>,
    source: &'s str,
    label: &'s str,
    nested_depth: usize,
}

impl HostModuleChecks<'_> {
    fn refuse(&mut self, span: Span, what: &str) {
        if self.error.is_none() {
            self.error = Some(Refusal::new(
                self.label,
                self.source,
                span,
                format!("{what} is not supported in a bundled script"),
            ));
        }
    }
}

impl<'a> Visit<'a> for HostModuleChecks<'_> {
    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.nested_depth += 1;
        walk::walk_function(self, it, flags);
        self.nested_depth -= 1;
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.nested_depth += 1;
        walk::walk_arrow_function_expression(self, it);
        self.nested_depth -= 1;
    }

    fn visit_static_block(&mut self, it: &StaticBlock<'a>) {
        self.nested_depth += 1;
        walk::walk_static_block(self, it);
        self.nested_depth -= 1;
    }

    fn visit_await_expression(&mut self, it: &AwaitExpression<'a>) {
        if self.nested_depth == 0 {
            self.refuse(it.span, "top-level `await`");
        }
        walk::walk_await_expression(self, it);
    }

    fn visit_for_of_statement(&mut self, it: &ForOfStatement<'a>) {
        if it.r#await && self.nested_depth == 0 {
            self.refuse(it.span, "top-level `for await`");
        }
        walk::walk_for_of_statement(self, it);
    }

    fn visit_import_expression(&mut self, it: &ImportExpression<'a>) {
        self.refuse(it.span, "dynamic `import()`");
        walk::walk_import_expression(self, it);
    }

    fn visit_import_meta(&mut self, it: &ImportMeta) {
        self.refuse(it.span, "`import.meta`");
    }
}

fn check_host_module_body<'a>(
    body: &ArenaVec<'a, Statement<'a>>,
    source: &str,
    label: &str,
) -> Result<(), Refusal> {
    let mut checks = HostModuleChecks { error: None, source, label, nested_depth: 0 };
    checks.visit_statements(body);
    if let Some(err) = checks.error {
        return Err(err);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::compile_web_host_functions;

    fn parses_as_script(js: &str) -> bool {
        let allocator = oxc_allocator::Allocator::default();
        let parsed = oxc_parser::Parser::new(&allocator, js, oxc_span::SourceType::cjs()).parse();
        !parsed.panicked && parsed.diagnostics.is_empty()
    }

    #[test]
    fn strips_types_and_registers_the_default_export() {
        let js = compile_web_host_functions(
            r#"
import type {HostFunctions, HostFunctionCall} from 'aether/host';
interface Opts { n: number }
type Id = string;
const label = (call: HostFunctionCall): string => String(call.args.name as string);
function count<T>(xs: T[]): number { return xs!.length; }
export default {
  'acme.log': {allowUntrusted: true, run: (call) => { console.log(label(call)); }},
  'acme.count': {run: ({args}: HostFunctionCall) => count<unknown>([args])},
} satisfies HostFunctions;
"#,
        )
        .unwrap();
        assert!(parses_as_script(&js), "{js}");
        for ts in ["interface", "type Id", ": string", "satisfies", "<T>", "as string", "import"] {
            assert!(!js.contains(ts), "{ts:?} left in:\n{js}");
        }
        assert!(js.contains("__ae_host_functions = {"), "{js}");
        assert!(js.contains("h.register(id, def.run"), "{js}");
        assert!(js.contains("allowUntrusted: def.allowUntrusted === true"), "{js}");
        assert!(js.contains("function count(xs)"), "{js}");
    }

    #[test]
    fn refuses_what_it_cannot_ship() {
        let refused = [
            ("import {log} from './log';\nexport default {};", "only `import type`"),
            ("export const x = 1;\nexport default {};", "only the default export"),
            ("enum E { A }\nexport default {};", "`enum`"),
            ("const x = 1;", "no default export"),
            ("export default function () {}", "must be an object"),
            ("export default {;", "does not parse"),
        ];
        for (source, message) in refused {
            let err = compile_web_host_functions(source).unwrap_err();
            assert!(err.contains(message), "{source:?}: {err}");
        }
    }

    #[test]
    fn keeps_type_only_specifier_imports_out() {
        let js = compile_web_host_functions(
            "import {type HostFunctions} from 'aether/host';\nexport default {} as HostFunctions;",
        )
        .unwrap();
        assert!(parses_as_script(&js), "{js}");
        assert!(!js.contains("aether/host"), "{js}");
    }

    #[test]
    fn compiles_custom_plugin_module_and_register_plugin_helper() {
        let js = super::compile_web_custom_plugin(
            r#"
import { registerPlugin, type PluginContext } from '/_aether/scripts/aether.js';

export interface TelemetryEvent {
  veid: number;
}

const seen: number[] = [];

registerPlugin('telemetry', {
  init(ctx: PluginContext): void {
    const target = ctx.root as Element;
    if (target) seen.push(1);
  },
});

export function getSeenCount(): number {
  return seen.length;
}
"#,
            "web/plugins/telemetry.ts",
        )
        .unwrap();
        let allocator = oxc_allocator::Allocator::default();
        let parsed = oxc_parser::Parser::new(&allocator, &js, oxc_span::SourceType::mjs()).parse();
        assert!(!parsed.panicked && parsed.diagnostics.is_empty(), "{js}");
        for ts in ["interface TelemetryEvent", "PluginContext", ": number", "as Element"] {
            assert!(!js.contains(ts), "{ts:?} left in:\n{js}");
        }
        assert!(js.contains("function registerPlugin(name, instance)"), "{js}");
        assert!(js.contains("window.AetherPlugins[name] = instance"), "{js}");
        assert!(
            js.contains("registerPlugin(\"telemetry\"")
                || js.contains("registerPlugin('telemetry'"),
            "{js}"
        );
        assert!(js.contains("export function getSeenCount()"), "{js}");
    }

    #[test]
    fn bundles_relative_ts_js_mjs_and_export_forms() {
        use super::compile_web_host_functions_with_resolver;
        use crate::resolver::MemoryFileResolver;
        use std::collections::HashMap;
        use std::path::{Path, PathBuf};

        let mut files = HashMap::new();
        files.insert(
            PathBuf::from("/app/src/lib/shared.mjs"),
            r#"
export const secret = 42;
export function double(n) { return n * 2; }
export default { kind: 'shared' };
"#
            .to_string(),
        );
        files.insert(
            PathBuf::from("/app/src/lib/diamond_a.ts"),
            r#"
import { double, type UnusedType } from './shared.mjs';
const local = 'from-a';
export function computeA(x: number): string { return local + ':' + double(x); }
export { secret as sharedSecret } from './shared.mjs';
"#
            .to_string(),
        );
        files.insert(
            PathBuf::from("/app/src/lib/diamond_b.js"),
            r#"
import sharedDef, * as sharedNs from './shared.mjs';
const local = 'from-b';
export const tag = local + ':' + sharedDef.kind + ':' + sharedNs.secret;
export default function formatB(v) { return tag + '=' + v; }
"#
            .to_string(),
        );
        files.insert(
            PathBuf::from("/app/src/lib/barrel.ts"),
            r#"
export * from './shared.mjs';
export * as ns from './diamond_a';
export const secret = 99;
export class Counter { value: number = 0; }
export const { p, q: [r, ...rest] } = { p: 1, q: [2, 3, 4] };
export function overloaded(x: string): string;
export function overloaded(x: number): number;
export function overloaded(x: string | number) { return x; }
export type Ignored = { a: number };
export default { 'acme.barrel': { run: () => overloaded(secret) } };
"#
            .to_string(),
        );
        files.insert(
            PathBuf::from("/app/src/host_functions/web/init.ts"),
            "export const booted = true;\n(globalThis as Record<string, unknown>).__init = true;\n"
                .to_string(),
        );
        files.insert(
            PathBuf::from("/app/src/host_functions/web/index.ts"),
            r#"
import type { HostFunctions } from 'aether/host';
import './init';
import { computeA, type AlsoIgnored, sharedSecret } from '../../lib/diamond_a';
import formatB, { tag as bTag } from '../../lib/diamond_b';
import barrelDef, { secret as barrelSecret, Counter, p, r, rest, ns } from '../../lib/barrel';

const local = 'from-entry';
const host = 'user-host-var';
const install = 'user-install-var';

export default {
  ...barrelDef,
  'acme.info': {
    run: () => [
      local, host, install, computeA(sharedSecret), formatB(bTag),
      barrelSecret, new Counter().value, p, r, rest.length, ns.sharedSecret,
    ],
  },
} satisfies HostFunctions;
"#
            .to_string(),
        );

        let resolver = MemoryFileResolver::new(files);
        let js = compile_web_host_functions_with_resolver(
            Path::new("/app/src/host_functions/web/index.ts"),
            Path::new("/app/src"),
            &resolver,
        )
        .unwrap();
        assert!(parses_as_script(&js), "{js}");
        assert!(js.starts_with("// Generated from src/host_functions/web/index.ts"), "{js}");
        // Diamond dependency `shared.mjs` must appear only once in the output.
        assert_eq!(js.matches("function double(n)").count(), 1, "{js}");
        assert_eq!(js.matches("kind: 'shared'").count() + js.matches("kind: \"shared\"").count(), 1, "{js}");
        // All 5 helper modules are scoped into their own IIFEs.
        for i in 0..5 {
            assert!(js.contains(&format!("var __ae_m{i} = (function () {{")), "missing __ae_m{i}:\n{js}");
        }
        assert!(!js.contains("var __ae_m5"), "unexpected extra module:\n{js}");
        // Type annotations stripped across all modules.
        for ts in ["satisfies", "UnusedType", "AlsoIgnored", "type Ignored", "aether/host", ": number", "as Record"] {
            assert!(!js.contains(ts), "{ts:?} left in:\n{js}");
        }
    }

    #[test]
    fn handles_anonymous_default_fn_class_and_prefix_collision() {
        use super::compile_web_host_functions_with_resolver;
        use crate::resolver::MemoryFileResolver;
        use std::collections::HashMap;
        use std::path::{Path, PathBuf};

        let mut files = HashMap::new();
        files.insert(
            PathBuf::from("/app/src/host_functions/fn.ts"),
            "export default function (x: number) { return x + 1; }\n".to_string(),
        );
        files.insert(
            PathBuf::from("/app/src/host_functions/cls.ts"),
            "export default class { v: number = 7; }\n".to_string(),
        );
        files.insert(
            PathBuf::from("/app/src/host_functions/web.ts"),
            r#"
import inc from './fn';
import Box from './cls';
const __ae_m0 = 'collide';
export default { 'acme.run': { run: () => inc(new Box().v) + __ae_m0 } };
"#
            .to_string(),
        );
        let resolver = MemoryFileResolver::new(files);
        let js = compile_web_host_functions_with_resolver(
            Path::new("/app/src/host_functions/web.ts"),
            Path::new("/app/src"),
            &resolver,
        )
        .unwrap();
        assert!(parses_as_script(&js), "{js}");
        assert!(js.contains("var __ae__m0 = (function () {"), "expected shifted prefix:\n{js}");
    }

    #[test]
    fn allows_type_only_cycle_and_rejects_value_cycles_and_traversal() {
        use super::compile_web_host_functions_with_resolver;
        use crate::resolver::MemoryFileResolver;
        use std::collections::HashMap;
        use std::path::{Path, PathBuf};

        // Type-only cycle is allowed.
        let mut ok_files = HashMap::new();
        ok_files.insert(
            PathBuf::from("/app/src/host_functions/a.ts"),
            "import type { B } from './b';\nexport interface A { b?: B }\nexport const a = 1;\n"
                .to_string(),
        );
        ok_files.insert(
            PathBuf::from("/app/src/host_functions/b.ts"),
            "import { a, type A } from './a';\nexport interface B { a?: A }\nexport const b = a + 1;\n"
                .to_string(),
        );
        ok_files.insert(
            PathBuf::from("/app/src/host_functions/web.ts"),
            "import { b } from './b';\nexport default { 'acme.b': { run: () => b } };\n".to_string(),
        );
        let js = compile_web_host_functions_with_resolver(
            Path::new("/app/src/host_functions/web.ts"),
            Path::new("/app/src"),
            &MemoryFileResolver::new(ok_files),
        )
        .unwrap();
        assert!(parses_as_script(&js), "{js}");

        // Value cycle is rejected with trace.
        let mut cyc = HashMap::new();
        cyc.insert(
            PathBuf::from("/app/src/host_functions/a.ts"),
            "import { b } from './b';\nexport const a = b;\n".to_string(),
        );
        cyc.insert(
            PathBuf::from("/app/src/host_functions/b.ts"),
            "import { a } from './a';\nexport const b = a;\n".to_string(),
        );
        cyc.insert(
            PathBuf::from("/app/src/host_functions/web.ts"),
            "import { a } from './a';\nexport default { 'acme.a': { run: () => a } };\n".to_string(),
        );
        let err = compile_web_host_functions_with_resolver(
            Path::new("/app/src/host_functions/web.ts"),
            Path::new("/app/src"),
            &MemoryFileResolver::new(cyc),
        )
        .unwrap_err();
        assert!(err.contains("circular import"), "{err}");
        assert!(err.contains("a.ts -> ") && err.contains("b.ts -> "), "{err}");

        // Self-cycle.
        let mut self_cyc = HashMap::new();
        self_cyc.insert(
            PathBuf::from("/app/src/host_functions/web.ts"),
            "import './web';\nexport default {};\n".to_string(),
        );
        let err = compile_web_host_functions_with_resolver(
            Path::new("/app/src/host_functions/web.ts"),
            Path::new("/app/src"),
            &MemoryFileResolver::new(self_cyc),
        )
        .unwrap_err();
        assert!(err.contains("circular import"), "{err}");

        // Lexical traversal outside src/ (AE1061).
        let cases = [
            ("import { x } from '../../secret';\nexport default {};", "AE1061"),
            ("import { x } from 'lodash';\nexport default {};", "bare or non-relative"),
            ("import { HostFunctions } from 'aether/host';\nexport default {};", "bare or non-relative"),
            ("import data from './data.json';\nexport default {};", "unsupported import extension"),
            ("import { x } from './missing';\nexport default {};", "cannot resolve"),
            ("export { x } from './missing';\nexport default {};", "re-exports are not supported"),
            ("export enum E { A }\nexport default {};", "`enum`"),
        ];
        for (src, expected) in cases {
            let mut m = HashMap::new();
            m.insert(PathBuf::from("/app/src/host_functions/web.ts"), src.to_string());
            let err = compile_web_host_functions_with_resolver(
                Path::new("/app/src/host_functions/web.ts"),
                Path::new("/app/src"),
                &MemoryFileResolver::new(m),
            )
            .unwrap_err();
            assert!(err.contains(expected), "{src:?} -> {err}");
        }

        // Helper rejecting enum, JSX, and duplicate export.
        for (helper_src, expected) in [
            ("export enum E { A }", "`enum`"),
            ("export const x = () => <div />;", "JSX syntax"),
            ("export const x = 1;\nexport { x };", "duplicate export"),
        ] {
            let mut m = HashMap::new();
            m.insert(PathBuf::from("/app/src/host_functions/h.tsx"), helper_src.to_string());
            m.insert(
                PathBuf::from("/app/src/host_functions/web.ts"),
                "import './h';\nexport default {};\n".to_string(),
            );
            let err = compile_web_host_functions_with_resolver(
                Path::new("/app/src/host_functions/web.ts"),
                Path::new("/app/src"),
                &MemoryFileResolver::new(m),
            )
            .unwrap_err();
            assert!(err.contains(expected), "{helper_src:?} -> {err}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_escaping_src_root() {
        use super::compile_web_host_functions_with_resolver;
        use crate::resolver::DiskFileResolver;
        use std::os::unix::fs::symlink;

        let dir = std::env::temp_dir()
            .join(format!("aether_host_fn_symlink_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src = dir.join("src");
        let host = src.join("host_functions");
        std::fs::create_dir_all(&host).unwrap();
        let secret = dir.join("secret.ts");
        std::fs::write(&secret, "export const secret = 1;\n").unwrap();
        symlink(&secret, host.join("escape.ts")).unwrap();
        std::fs::write(
            host.join("web.ts"),
            "import { secret } from './escape';\nexport default { 'acme.s': { run: () => secret } };\n",
        )
        .unwrap();

        let err = compile_web_host_functions_with_resolver(
            &host.join("web.ts"),
            &src,
            &DiskFileResolver,
        )
        .unwrap_err();
        assert!(err.contains("AE1061") && err.contains("symlink"), "{err}");

        // Entry itself as escaping symlink.
        std::fs::remove_file(host.join("web.ts")).unwrap();
        symlink(&secret, host.join("web.ts")).unwrap();
        let err = compile_web_host_functions_with_resolver(
            &host.join("web.ts"),
            &src,
            &DiskFileResolver,
        )
        .unwrap_err();
        assert!(err.contains("AE1061") && err.contains("symlink"), "{err}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn symlink_confinement_handles_dot_root_and_fails_closed() {
        use super::{check_symlink_confined, compile_web_host_functions_with_resolver};
        use crate::resolver::FileResolver;
        use std::path::{Path, PathBuf};

        // Direct fail-closed check: (None, Some(_)) must return AE1061.
        let err = check_symlink_confined(
            None,
            Some(Path::new("/etc/passwd")),
            Path::new("."),
            "host_functions/web.ts",
        )
        .unwrap_err();
        assert!(err.contains("AE1061"), "{err}");

        // Resolver mimicking `std::fs::canonicalize` against a virtual cwd without
        // mutating process-wide cwd (returns None for empty path `""`).
        struct RelDiskResolver {
            cwd: PathBuf,
            root_unresolvable: bool,
        }
        impl FileResolver for RelDiskResolver {
            fn read_to_string(&self, path: &Path) -> Result<String, std::io::Error> {
                std::fs::read_to_string(self.cwd.join(path))
            }
            fn canonical_path(&self, path: &Path) -> Option<PathBuf> {
                if path.as_os_str().is_empty() {
                    return None;
                }
                if self.root_unresolvable && path == Path::new(".") {
                    return None;
                }
                std::fs::canonicalize(self.cwd.join(path)).ok()
            }
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let dir = std::env::temp_dir()
                .join(format!("aether_host_fn_dot_root_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let src = dir.join("src");
            std::fs::create_dir_all(src.join("host_functions")).unwrap();
            let outside = dir.join("outside.ts");
            std::fs::write(&outside, "export const x = 1;\n").unwrap();
            std::fs::write(src.join("host_functions/ok.ts"), "export const ok = 2;\n").unwrap();
            symlink(&outside, src.join("host_functions/escape.ts")).unwrap();
            std::fs::write(
                src.join("host_functions/web.ts"),
                "import { ok } from './ok';\nexport default { 'a.ok': { run: () => ok } };\n",
            )
            .unwrap();

            let resolver = RelDiskResolver { cwd: src.clone(), root_unresolvable: false };
            for root in [Path::new("."), Path::new("./"), Path::new("")] {
                let js = compile_web_host_functions_with_resolver(
                    Path::new("./host_functions/web.ts"),
                    root,
                    &resolver,
                )
                .unwrap();
                assert!(parses_as_script(&js), "{js}");
            }

            // Fail closed if src_root cannot be canonicalized while the entry can.
            let unresolvable = RelDiskResolver { cwd: src.clone(), root_unresolvable: true };
            let err = compile_web_host_functions_with_resolver(
                Path::new("./host_functions/web.ts"),
                Path::new("."),
                &unresolvable,
            )
            .unwrap_err();
            assert!(err.contains("AE1061"), "{err}");

            // Escaping symlink must still be rejected with src_root = ".".
            std::fs::write(
                src.join("host_functions/web.ts"),
                "import { x } from './escape';\nexport default { 'a.x': { run: () => x } };\n",
            )
            .unwrap();
            for root in [Path::new("."), Path::new("./"), Path::new("")] {
                let err = compile_web_host_functions_with_resolver(
                    Path::new("./host_functions/web.ts"),
                    root,
                    &resolver,
                )
                .unwrap_err();
                assert!(err.contains("AE1061"), "{root:?}: {err}");
            }

            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn handles_abstract_class_and_rejects_tla_dynamic_import_and_import_meta() {
        use super::compile_web_host_functions_with_resolver;
        use crate::resolver::MemoryFileResolver;
        use std::collections::HashMap;
        use std::path::{Path, PathBuf};

        // Helper `export abstract class` is preserved and stripped cleanly.
        let mut files = HashMap::new();
        files.insert(
            PathBuf::from("/app/src/host_functions/base.ts"),
            "export abstract class Base { abstract n(): number; label(): string { return 'ok'; } }\n"
                .to_string(),
        );
        files.insert(
            PathBuf::from("/app/src/host_functions/web.ts"),
            r#"
import { Base } from './base';
type ImportedType = import('./base').Base;
class Impl extends Base { n() { return 3; } }
export default {
  'acme.async': { run: async () => await Promise.resolve((new Impl() as ImportedType).label()) },
};
"#
            .to_string(),
        );
        let js = compile_web_host_functions_with_resolver(
            Path::new("/app/src/host_functions/web.ts"),
            Path::new("/app/src"),
            &MemoryFileResolver::new(files),
        )
        .unwrap();
        assert!(parses_as_script(&js), "{js}");
        assert!(js.contains("class Base"), "{js}");
        assert!(!js.contains("abstract"), "{js}");

        let refused = [
            ("export abstract class Base {}\nexport default {};", "only the default export"),
            ("const v = await Promise.resolve(1);\nexport default {};", "top-level `await`"),
            ("for await (const x of xs) {}\nexport default {};", "top-level `for await`"),
            ("class C extends (await f()) {}\nexport default {};", "top-level `await`"),
            ("export default { a: { run: () => import('./x') } };", "dynamic `import()`"),
            ("export default { a: { run: async () => await import('https://x') } };", "dynamic `import()`"),
            ("export default { a: { run: () => import.meta.url } };", "`import.meta`"),
        ];
        for (src, expected) in refused {
            let mut m = HashMap::new();
            m.insert(PathBuf::from("/app/src/host_functions/web.ts"), src.to_string());
            let err = compile_web_host_functions_with_resolver(
                Path::new("/app/src/host_functions/web.ts"),
                Path::new("/app/src"),
                &MemoryFileResolver::new(m),
            )
            .unwrap_err();
            assert!(err.contains(expected), "{src:?} -> {err}");
        }
    }

    #[test]
    fn executes_bundled_host_functions_in_boa() {
        use super::compile_web_host_functions_with_resolver;
        use crate::resolver::MemoryFileResolver;
        use boa_engine::{Context, Source};
        use std::collections::HashMap;
        use std::path::{Path, PathBuf};

        let mut files = HashMap::new();
        files.insert(
            PathBuf::from("/app/src/lib/shared.mjs"),
            r#"
globalThis.__order.push('shared');
globalThis.__sharedEvals = (globalThis.__sharedEvals || 0) + 1;
export const secret = 42;
export let count = 0;
export function inc() { count += 1; return count; }
export function double(n) { return n * 2; }
export default { kind: 'shared-default' };
"#
            .to_string(),
        );
        files.insert(
            PathBuf::from("/app/src/lib/a.ts"),
            r#"
import { double, inc, type Unused } from './shared.mjs';
globalThis.__order.push('a');
const local = 'A';
export function fromA(x: number): string { return local + ':' + double(x) + ':' + inc(); }
export { secret as sharedSecret } from './shared.mjs';
"#
            .to_string(),
        );
        files.insert(
            PathBuf::from("/app/src/lib/b.js"),
            r#"
import def, * as ns from './shared.mjs';
globalThis.__order.push('b');
const local = 'B';
export const tag = local + ':' + def.kind + ':' + ns.secret;
export function readLiveCount() { return ns.count; }
export default function formatB(v) { return tag + '=' + v; }
"#
            .to_string(),
        );
        files.insert(
            PathBuf::from("/app/src/lib/star_only.ts"),
            "export * from './shared.mjs';\n".to_string(),
        );
        files.insert(
            PathBuf::from("/app/src/lib/barrel.ts"),
            r#"
export * from './shared.mjs';
export * as aNs from './a';
export const secret = 99;
export abstract class Base {
  abstract num(): number;
  tag(): string { return 'ok:' + this.num(); }
}
export const { p, ...extra } = { p: 1, z: 9 };
export const [r, ...rest] = [2, 3, 4];
export const { q: [nested] } = { q: [5] };
export function overloaded(x: string): string;
export function overloaded(x: number): number;
export function overloaded(x: string | number) { return typeof x + ':' + x; }
export default {
  'acme.barrel': { allowUntrusted: true, run: () => overloaded(secret) },
};
"#
            .to_string(),
        );
        files.insert(
            PathBuf::from("/app/src/lib/anon_fn.ts"),
            "export default function (x: number) { return x + 10; }\n".to_string(),
        );
        files.insert(
            PathBuf::from("/app/src/lib/anon_cls.ts"),
            "export default class { v: number = 7; }\n".to_string(),
        );
        files.insert(
            PathBuf::from("/app/src/host_functions/web/init.ts"),
            "globalThis.__order.push('init');\n".to_string(),
        );
        files.insert(
            PathBuf::from("/app/src/host_functions/web.ts"),
            r#"
import type { HostFunctions } from 'aether/host';
import './web/init';
const local = 'ENTRY';
const host = 'user-host';
const install = 'user-install';
const __ae_m0 = 'user-ae-m0';

function useHoisted() { return anonFn(new AnonCls().v); }

import { fromA, sharedSecret, type Ignored } from '../lib/a';
import formatB, { tag as bTag, readLiveCount } from '../lib/b';
import * as starOnly from '../lib/star_only';
import barrelDef, * as barrelNs from '../lib/barrel';
import { secret as barrelSecret, Base, p, r, rest, extra, nested, aNs } from '../lib/barrel';
import anonFn from '../lib/anon_fn';
import AnonCls from '../lib/anon_cls';

class Derived extends Base { num(): number { return 12; } }

export default {
  ...barrelDef,
  'acme.info': {
    run: () => ({
      local, host, install, __ae_m0,
      sharedEvals: (globalThis as Record<string, unknown>).__sharedEvals,
      order: (globalThis as Record<string, unknown>).__order,
      fromA: fromA(sharedSecret),
      liveCountNs: readLiveCount(),
      liveCountReexport: barrelNs.count,
      formatB: formatB(bTag),
      barrelSecret,
      starOnlyHasDefault: 'default' in starOnly,
      abstractTag: new Derived().tag(),
      destruct: { p, r, rest, extra, nested },
      aNsSecret: aNs.sharedSecret,
      hoisted: useHoisted(),
    }),
  },
} satisfies HostFunctions;
"#
            .to_string(),
        );

        let js = compile_web_host_functions_with_resolver(
            Path::new("/app/src/host_functions/web.ts"),
            Path::new("/app/src"),
            &MemoryFileResolver::new(files),
        )
        .unwrap();

        let mut ctx = Context::default();
        let harness = r#"
            globalThis.__order = [];
            globalThis.__reg = {};
            globalThis.window = {
              AetherPlugins: {
                actions: {
                  host: {
                    register(id, fn, opts) { globalThis.__reg[id] = { fn, opts }; },
                  },
                },
              },
            };
        "#;
        ctx.eval(Source::from_bytes(harness.as_bytes())).unwrap();
        ctx.eval(Source::from_bytes(js.as_bytes())).expect("bundled JS failed to execute");
        let probe = r#"
            JSON.stringify({
              ids: Object.keys(globalThis.__reg).sort(),
              barrelUntrusted: globalThis.__reg['acme.barrel'].opts.allowUntrusted,
              infoUntrusted: globalThis.__reg['acme.info'].opts.allowUntrusted,
              barrelOut: globalThis.__reg['acme.barrel'].fn(),
              info: globalThis.__reg['acme.info'].fn(),
            })
        "#;
        let out = ctx.eval(Source::from_bytes(probe.as_bytes())).unwrap();
        let text = out.as_string().unwrap().to_std_string().unwrap();
        let actual: serde_json::Value = serde_json::from_str(&text).unwrap();
        let expected = serde_json::json!({
            "ids": ["acme.barrel", "acme.info"],
            "barrelUntrusted": true,
            "infoUntrusted": false,
            "barrelOut": "number:99",
            "info": {
                "local": "ENTRY",
                "host": "user-host",
                "install": "user-install",
                "__ae_m0": "user-ae-m0",
                "sharedEvals": 1,
                "order": ["init", "shared", "a", "b"],
                "fromA": "A:84:1",
                "liveCountNs": 1,
                "liveCountReexport": 1,
                "formatB": "B:shared-default:42=B:shared-default:42",
                "barrelSecret": 99,
                "starOnlyHasDefault": false,
                "abstractTag": "ok:12",
                "destruct": { "p": 1, "r": 2, "rest": [3, 4], "extra": { "z": 9 }, "nested": 5 },
                "aNsSecret": 42,
                "hoisted": 17,
            },
        });
        assert_eq!(actual, expected);
    }
}

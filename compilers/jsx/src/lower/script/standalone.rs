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

//! One plain script from a TypeScript module and what it imports
//! (`aether_compiler_cli --emit-script`): the script sets
//! `globalThis.<global>` to the module's default export and touches nothing
//! else of the page or engine that runs it.
//!
//! The emission is the host function bundler's (`host_functions.rs`): each
//! module in a function of its own, dependencies first, evaluated once, types
//! erased. This file finds the modules, and reports what is wrong with them to
//! the sink with the codes a screen's imports have.
//!
//! An import from a native view package takes its `module`
//! (native_views/README.md §8.5). Such a module usually holds hooks and
//! components for screens too, so only the declarations the script uses are
//! kept ([`keep_exports`]).

use super::super::package_modules::{app_dirs_of, is_package_component, quoted_names};
use super::super::*;
use super::host_functions::{
    choose_prefix, collect_binding_names, emit_helper_module, is_relative_specifier,
    is_supported_host_ext, module_label, LoadedModule,
};
use crate::driver::{nesting_limit_diagnostic, parse_error_diagnostic, source_limit_diagnostic};
use crate::resolver::{is_type_only_import, is_type_only_reexport};
use aether_web_ssr::native_views::{native_view_component_for_package, native_view_package_module};
use oxc_ast_visit::Visit;
use std::collections::{BTreeMap, BTreeSet};

/// A name one module takes from another.
struct TakenName {
    name: String,
    span: Span,
}

/// One `import` or re-export of a module.
struct Dependency {
    specifier: String,
    span: Span,
    /// The names used as values; a name only used as a type is not one.
    names: Vec<TakenName>,
    /// `import * as ns`, `export * from` or `export * as ns from`.
    everything: bool,
}

/// What the text of one module imports and exports.
#[derive(Default)]
struct ModuleShape {
    dependencies: Vec<Dependency>,
    /// Value exports by name, `default` included.
    exports: BTreeSet<String>,
    /// The specifiers of its `export * from`.
    stars: Vec<String>,
}

/// The module of a native view package.
struct PackageSource {
    component: String,
    /// The whole file; `Node::source` is what is kept of it.
    text: String,
    exports: BTreeSet<String>,
    requested: BTreeSet<String>,
    everything: bool,
}

struct Node {
    /// The file as diagnostics name it.
    path: PathBuf,
    label: String,
    source: String,
    source_type: SourceType,
    shape: ModuleShape,
    /// Specifier -> node and the import's span.
    deps: BTreeMap<String, (usize, Span)>,
    package: Option<PackageSource>,
}

struct Bundler<'a> {
    resolver: &'a dyn FileResolver,
    root: PathBuf,
    real_root: Option<PathBuf>,
    sink: &'a mut DiagnosticSink,
    nodes: Vec<Node>,
    /// A file's canonical path when there is one, or a package's name.
    by_key: HashMap<PathBuf, usize>,
}

/// Bundles `entry` into a script that sets `globalThis.<global>` to its default
/// export. `Err` when anything was reported.
pub(crate) fn bundle_script(
    entry: &Path,
    resolve_dir: Option<&Path>,
    global: &str,
    resolver: &dyn FileResolver,
    sink: &mut DiagnosticSink,
) -> Result<String, CompileError> {
    let root = import_root(resolve_dir, entry);
    let entry = normalize_lexically(entry);
    let source = resolver
        .read_to_string(&entry)
        .map_err(|source| CompileError::Io { path: entry.clone(), source })?;
    let root_probe = if root.as_os_str().is_empty() { Path::new(".") } else { &root };
    let real_root = resolver.canonical_path(root_probe);
    let mut bundler =
        Bundler { resolver, root, real_root, sink, nodes: Vec::new(), by_key: HashMap::new() };
    if !is_within(&entry, &bundler.root) {
        let message = format!(
            "'{}' is outside the source root '{}'.",
            entry.display(),
            bundler.root.display()
        );
        bundler.sink.push(AetherDiagnostic::error_code(
            DiagnosticCode::ImportOutsideSourceRoot,
            message,
            entry.to_string_lossy(),
        ));
        return Err(CompileError::Aborted);
    }
    let key = resolver.canonical_path(&entry).unwrap_or_else(|| entry.clone());
    let index = bundler.add_file(key, entry, source);
    bundler.load_all(index);
    bundler.check_imported_names();
    if !bundler.exports_of(index, &mut HashSet::new()).contains("default") {
        let path = bundler.nodes[index].path.clone();
        bundler.report(
            DiagnosticCode::MissingDefaultScreenExport,
            Some("Missing Default Export"),
            index,
            Span::empty(0),
            format!(
                "'{}' has no default export, so there is nothing to set `globalThis.{global}` to.",
                path.display()
            ),
        );
    }
    if bundler.sink.has_errors() || bundler.sink.has_fatal() {
        return Err(CompileError::Aborted);
    }
    let order = bundler.evaluation_order(index).ok_or(CompileError::Aborted)?;
    bundler.emit(&order, index, global)
}

impl Bundler<'_> {
    fn report(
        &mut self,
        code: DiagnosticCode,
        title: Option<&str>,
        node: usize,
        span: Span,
        message: String,
    ) {
        let node = &self.nodes[node];
        // A package module is reported in the file as written, whose line
        // numbers `keep_exports` keeps.
        let source = node.package.as_ref().map_or(&node.source, |p| &p.text);
        let at = LineIndex::new(source)
            .resolve_span(span.start as usize, span.end.saturating_sub(span.start) as usize);
        let mut diag =
            AetherDiagnostic::error_code(code, message, node.path.to_string_lossy()).with_span(at);
        if let Some(title) = title {
            diag = diag.with_title(title);
        }
        self.sink.push(diag);
    }

    fn add_file(&mut self, key: PathBuf, path: PathBuf, source: String) -> usize {
        let label = module_label(&path, &self.root);
        let source_type =
            SourceType::from_path(&path).unwrap_or(SourceType::ts()).with_module(true);
        let shape = self.read_shape(&source, source_type, &path);
        let index = self.nodes.len();
        self.nodes.push(Node {
            path,
            label,
            source,
            source_type,
            shape,
            deps: BTreeMap::new(),
            package: None,
        });
        self.by_key.insert(key, index);
        index
    }

    /// Parses `source` under the limits every source has; what is wrong is
    /// reported and leaves the shape empty.
    fn read_shape(&mut self, source: &str, source_type: SourceType, path: &Path) -> ModuleShape {
        let path = path.to_string_lossy();
        if let Err(violation) = prescan::check_source(source) {
            self.sink.push(source_limit_diagnostic(&violation, source, &path));
            return ModuleShape::default();
        }
        let allocator = Allocator::default();
        let parsed = Parser::new(&allocator, source, source_type).parse();
        if !parsed.diagnostics.is_empty() {
            let lines = LineIndex::new(source);
            for error in &parsed.diagnostics {
                self.sink.push(parse_error_diagnostic(error, &lines, &path));
            }
            return ModuleShape::default();
        }
        if let Err(violation) = limits::check_program(&parsed.program) {
            self.sink.push(nesting_limit_diagnostic(&violation, source, &path));
            return ModuleShape::default();
        }
        shape_of(&parsed.program)
    }

    /// Loads everything `entry` reaches. A package module is cut down to the
    /// names asked of it, and looked at again when a later file asks for more.
    fn load_all(&mut self, entry: usize) {
        let mut pending = vec![entry];
        while let Some(index) = pending.pop() {
            let shape = std::mem::take(&mut self.nodes[index].shape);
            let mut deps = BTreeMap::new();
            for dep in &shape.dependencies {
                let known = self.nodes.len();
                let Some(target) = self.resolve(index, dep) else { continue };
                deps.insert(dep.specifier.clone(), (target, dep.span));
                let asked_for_more = self.request(index, target, dep);
                if (target >= known || asked_for_more) && !pending.contains(&target) {
                    pending.push(target);
                }
            }
            self.nodes[index].deps = deps;
            self.nodes[index].shape = shape;
        }
    }

    /// Records what `dep` takes from a package. Returns whether that changed
    /// what is kept of it.
    fn request(&mut self, importer: usize, target: usize, dep: &Dependency) -> bool {
        let source_type = self.nodes[target].source_type;
        let Some(package) = self.nodes[target].package.as_mut() else { return false };
        let mut changed = dep.everything && !std::mem::replace(&mut package.everything, true);
        let mut problems: Vec<(Span, String)> = Vec::new();
        for taken in &dep.names {
            if is_package_component(&taken.name, &package.component) {
                problems.push((
                    taken.span,
                    format!(
                        "`{}` is the native view of '{}'; a script has no views, so it can't use it.",
                        taken.name, dep.specifier
                    ),
                ));
            } else if package.exports.contains(&taken.name) {
                changed |= package.requested.insert(taken.name.clone());
            } else {
                let mut names = vec![package.component.clone()];
                names.extend(package.exports.iter().filter(|n| *n != "default").cloned());
                problems.push((
                    taken.span,
                    format!(
                        "'{}' has no export named `{}`; it exports {}.",
                        dep.specifier,
                        taken.name,
                        quoted_names(&names)
                    ),
                ));
            }
        }
        if changed {
            let kept = if package.everything {
                package.text.clone()
            } else {
                keep_exports(&package.text, source_type, &package.requested)
            };
            let node = &mut self.nodes[target];
            let allocator = Allocator::default();
            node.shape =
                shape_of(&Parser::new(&allocator, &kept, node.source_type).parse().program);
            node.source = kept;
        }
        for (span, message) in problems {
            self.report(
                DiagnosticCode::UnresolvedImportedComponent,
                Some("Unresolved Import"),
                importer,
                span,
                message,
            );
        }
        changed
    }

    /// The node `dep` of `importer` names, read if it is new; `None` after
    /// reporting why there is none.
    fn resolve(&mut self, importer: usize, dep: &Dependency) -> Option<usize> {
        let specifier = dep.specifier.as_str();
        if !is_relative_specifier(specifier) {
            if let Some(component) = native_view_component_for_package(specifier) {
                return self.package_node(importer, dep, component);
            }
            self.report(
                DiagnosticCode::ForbiddenModuleImport,
                None,
                importer,
                dep.span,
                format!("A script can import relative files and native view packages, not '{specifier}'. Use `import type` if only its types are needed."),
            );
            return None;
        }
        if self.nodes[importer].package.is_some() {
            self.report(
                DiagnosticCode::ImportOutsideSourceRoot,
                None,
                importer,
                dep.span,
                format!("A package's `module` is one file, so it can't import '{specifier}'. Use `import type` if only its types are needed."),
            );
            return None;
        }
        let parent = self.nodes[importer].path.parent().unwrap_or_else(|| Path::new(""));
        let requested = normalize_lexically(&parent.join(specifier));
        let candidates = confined_candidates(&requested, &self.root);
        if candidates.is_empty() {
            self.report_outside_root(importer, dep);
            return None;
        }
        for candidate in &candidates {
            let extension = candidate.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !is_supported_host_ext(extension) {
                self.report(
                    DiagnosticCode::ForbiddenModuleImport,
                    None,
                    importer,
                    dep.span,
                    format!("A script can import .ts, .tsx, .mts, .js, .jsx and .mjs files, not '{specifier}'."),
                );
                return None;
            }
            let real = self.resolver.canonical_path(candidate);
            if let (Some(root), Some(real)) = (&self.real_root, &real) {
                if !is_within(real, root) {
                    self.report_outside_root(importer, dep);
                    return None;
                }
            }
            let key = real.unwrap_or_else(|| candidate.clone());
            if let Some(&index) = self.by_key.get(&key) {
                return Some(index);
            }
            match self.resolver.read_to_string(candidate) {
                Ok(source) => return Some(self.add_file(key, candidate.clone(), source)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    self.report(
                        DiagnosticCode::ModuleNotFound,
                        None,
                        importer,
                        dep.span,
                        format!("'{}' could not be read: {e}.", candidate.display()),
                    );
                    return None;
                }
            }
        }
        let tried: Vec<String> = candidates.iter().map(|c| c.display().to_string()).collect();
        self.report(
            DiagnosticCode::ModuleNotFound,
            None,
            importer,
            dep.span,
            format!("Module '{specifier}' was not found (looked for {}).", tried.join(", ")),
        );
        None
    }

    fn report_outside_root(&mut self, importer: usize, dep: &Dependency) {
        let message = format!(
            "Import '{}' resolves outside the source root '{}'.",
            dep.specifier,
            self.root.display()
        );
        self.report(DiagnosticCode::ImportOutsideSourceRoot, None, importer, dep.span, message);
    }

    fn package_node(
        &mut self,
        importer: usize,
        dep: &Dependency,
        component: String,
    ) -> Option<usize> {
        let key = PathBuf::from(&dep.specifier);
        if let Some(&index) = self.by_key.get(&key) {
            return Some(index);
        }
        let module = match native_view_package_module(&dep.specifier, &app_dirs_of(&self.root)) {
            Some(Ok(module)) => Some(module),
            Some(Err(error)) => {
                self.report(
                    DiagnosticCode::ModuleNotFound,
                    None,
                    importer,
                    dep.span,
                    format!("The module of '{}' could not be read ({error}).", dep.specifier),
                );
                return None;
            }
            None => None,
        };
        // A package without a module still gets a node: an import of its types
        // alone has to bind to something.
        let (path, text) =
            module.map_or_else(|| (key.clone(), String::new()), |m| (m.path, m.source));
        let source_type =
            SourceType::from_path(&path).unwrap_or(SourceType::ts()).with_module(true);
        let exports = self.read_shape(&text, source_type, &path).exports;
        let index = self.nodes.len();
        self.nodes.push(Node {
            label: dep.specifier.clone(),
            path,
            source: String::new(),
            source_type,
            shape: ModuleShape::default(),
            deps: BTreeMap::new(),
            package: Some(PackageSource {
                component,
                text,
                exports,
                requested: BTreeSet::new(),
                everything: false,
            }),
        });
        self.by_key.insert(key, index);
        Some(index)
    }

    /// The names node `index` exports, through its `export *`.
    fn exports_of(&self, index: usize, seen: &mut HashSet<usize>) -> BTreeSet<String> {
        if !seen.insert(index) {
            return BTreeSet::new();
        }
        let node = &self.nodes[index];
        let mut names = node.shape.exports.clone();
        for star in &node.shape.stars {
            if let Some(&(target, _)) = node.deps.get(star) {
                let mut more = self.exports_of(target, seen);
                more.remove("default");
                names.append(&mut more);
            }
        }
        names
    }

    /// Reports a name imported from a file that doesn't export it. Names taken
    /// from a package were checked as they were requested.
    fn check_imported_names(&mut self) {
        let mut problems: Vec<(usize, Span, String)> = Vec::new();
        for (index, node) in self.nodes.iter().enumerate() {
            for dep in &node.shape.dependencies {
                let Some(&(target, _)) = node.deps.get(&dep.specifier) else { continue };
                if self.nodes[target].package.is_some() {
                    continue;
                }
                let exports = self.exports_of(target, &mut HashSet::new());
                for taken in dep.names.iter().filter(|t| !exports.contains(&t.name)) {
                    let message = if taken.name == "default" {
                        format!("'{}' has no default export.", dep.specifier)
                    } else {
                        format!("'{}' has no export named `{}`.", dep.specifier, taken.name)
                    };
                    problems.push((index, taken.span, message));
                }
            }
        }
        // A module that did not parse exports nothing; its syntax error is the
        // finding.
        if self.sink.has_fatal() {
            return;
        }
        for (index, span, message) in problems {
            self.report(
                DiagnosticCode::UnresolvedImportedComponent,
                Some("Unresolved Import"),
                index,
                span,
                message,
            );
        }
    }

    /// Every node `entry` reaches, dependencies first. A cycle is reported:
    /// imports are bound when a module is evaluated, so one of its modules
    /// would read the other before it has run.
    fn evaluation_order(&mut self, entry: usize) -> Option<Vec<usize>> {
        let mut order = Vec::new();
        let mut done: HashSet<usize> = HashSet::new();
        // (node, its dependencies, how many were visited)
        let mut stack: Vec<(usize, Vec<(usize, Span)>, usize)> =
            vec![(entry, self.nodes[entry].deps.values().copied().collect(), 0)];
        while let Some((index, deps, next)) = stack.last_mut() {
            let index = *index;
            let Some(&(target, span)) = deps.get(*next) else {
                order.push(index);
                done.insert(index);
                stack.pop();
                continue;
            };
            *next += 1;
            if done.contains(&target) {
                continue;
            }
            if let Some(at) = stack.iter().position(|(open, ..)| *open == target) {
                let mut chain: Vec<&str> =
                    stack[at..].iter().map(|(n, ..)| self.nodes[*n].label.as_str()).collect();
                chain.push(&self.nodes[target].label);
                let message = format!("Circular import: {}.", chain.join(" -> "));
                self.report(
                    DiagnosticCode::CompilationFailure,
                    Some("Circular Import"),
                    index,
                    span,
                    message,
                );
                return None;
            }
            stack.push((target, self.nodes[target].deps.values().copied().collect(), 0));
        }
        Some(order)
    }

    fn emit(
        &mut self,
        order: &[usize],
        entry: usize,
        global: &str,
    ) -> Result<String, CompileError> {
        let sources: Vec<&str> = order.iter().map(|&i| self.nodes[i].source.as_str()).collect();
        let prefix = choose_prefix(&sources);
        let position: HashMap<usize, usize> =
            order.iter().enumerate().map(|(position, &index)| (index, position)).collect();
        let mut body = String::new();
        for (at, &index) in order.iter().enumerate() {
            let node = &self.nodes[index];
            let module = LoadedModule {
                label: node.label.clone(),
                source: node.source.clone(),
                source_type: node.source_type,
                deps: node
                    .deps
                    .iter()
                    .map(|(specifier, (target, _))| (specifier.clone(), position[target]))
                    .collect(),
            };
            match emit_helper_module(&module, &prefix) {
                Ok(js) => body
                    .push_str(&format!("  var {prefix}m{at} = (function () {{\n{js}\n  }})();\n")),
                Err(refusal) => {
                    self.report(
                        DiagnosticCode::UnsupportedScriptConstruct,
                        None,
                        index,
                        refusal.span,
                        format!("{}.", refusal.message),
                    );
                }
            }
        }
        if self.sink.has_errors() || self.sink.has_fatal() {
            return Err(CompileError::Aborted);
        }
        Ok(format!(
            "// Generated from {} by the Aether compiler.\n(function () {{\n  'use strict';\n{body}  globalThis.{global} = {prefix}m{}.default;\n}})();\n",
            self.nodes[entry].label, position[&entry]
        ))
    }
}

/// Whether anything reads `binding` as a value. TypeScript drops an import
/// nothing does.
fn used_as_value(scoping: &oxc_semantic::Scoping, binding: &BindingIdentifier<'_>) -> bool {
    binding
        .symbol_id
        .get()
        .is_some_and(|symbol| scoping.get_resolved_references(symbol).any(|r| r.is_value()))
}

fn shape_of(program: &Program<'_>) -> ModuleShape {
    let scoping = oxc_semantic::SemanticBuilder::new().build(program).semantic.into_scoping();
    let mut shape = ModuleShape::default();
    for stmt in &program.body {
        match stmt {
            Statement::ImportDeclaration(import) if !is_type_only_import(import) => {
                let mut dep = Dependency {
                    specifier: import.source.value.to_string(),
                    span: import.span,
                    names: Vec::new(),
                    everything: false,
                };
                for spec in import.specifiers.iter().flatten() {
                    match spec {
                        ImportDeclarationSpecifier::ImportSpecifier(s)
                            if !s.import_kind.is_type() && used_as_value(&scoping, &s.local) =>
                        {
                            dep.names.push(TakenName {
                                name: s.imported.name().to_string(),
                                span: s.span,
                            });
                        }
                        ImportDeclarationSpecifier::ImportDefaultSpecifier(s)
                            if used_as_value(&scoping, &s.local) =>
                        {
                            dep.names.push(TakenName { name: "default".to_owned(), span: s.span });
                        }
                        ImportDeclarationSpecifier::ImportNamespaceSpecifier(s)
                            if used_as_value(&scoping, &s.local) =>
                        {
                            dep.everything = true;
                        }
                        _ => {}
                    }
                }
                shape.dependencies.push(dep);
            }
            Statement::ExportFromDeclaration(export) if !is_type_only_reexport(export) => {
                let mut names = Vec::new();
                for s in export.specifiers.iter().filter(|s| !s.export_kind.is_type()) {
                    shape.exports.insert(s.exported.name().to_string());
                    names.push(TakenName { name: s.local.name().to_string(), span: s.span });
                }
                shape.dependencies.push(Dependency {
                    specifier: export.source.value.to_string(),
                    span: export.span,
                    names,
                    everything: false,
                });
            }
            Statement::ExportAllDeclaration(export) if !export.export_kind.is_type() => {
                let specifier = export.source.value.to_string();
                match &export.exported {
                    Some(name) => {
                        shape.exports.insert(name.name().to_string());
                    }
                    None => shape.stars.push(specifier.clone()),
                }
                shape.dependencies.push(Dependency {
                    specifier,
                    span: export.span,
                    names: Vec::new(),
                    everything: true,
                });
            }
            Statement::ExportDefaultDeclaration(export) => {
                let is_value = match &export.declaration {
                    ExportDefaultDeclarationKind::TSInterfaceDeclaration(_) => false,
                    ExportDefaultDeclarationKind::FunctionDeclaration(f) => {
                        f.body.is_some() && !f.declare
                    }
                    ExportDefaultDeclarationKind::ClassDeclaration(c) => !c.declare,
                    _ => true,
                };
                if is_value {
                    shape.exports.insert("default".to_owned());
                }
            }
            Statement::ExportDeclaration(export) => {
                shape.exports.extend(declared_names(&export.declaration));
            }
            Statement::ExportNamedDeclaration(export) if !export.export_kind.is_type() => {
                for s in export.specifiers.iter().filter(|s| !s.export_kind.is_type()) {
                    shape.exports.insert(s.exported.name().to_string());
                }
            }
            _ => {}
        }
    }
    shape
}

/// The values a declaration declares; none for a type or a `declare`.
fn declared_names(decl: &Declaration<'_>) -> Vec<String> {
    let mut names = Vec::new();
    match decl {
        Declaration::VariableDeclaration(v) if !v.declare => {
            for declarator in &v.declarations {
                collect_binding_names(&declarator.id, &mut names);
            }
        }
        Declaration::FunctionDeclaration(f) if f.body.is_some() && !f.declare => {
            names.extend(f.id.as_ref().map(|id| id.name.to_string()));
        }
        Declaration::ClassDeclaration(c) if !c.declare => {
            names.extend(c.id.as_ref().map(|id| id.name.to_string()));
        }
        Declaration::TSEnumDeclaration(e) if !e.declare => names.push(e.id.name.to_string()),
        _ => {}
    }
    names
}

/// The top-level symbols a statement reads as values.
struct RootReads<'s> {
    scoping: &'s oxc_semantic::Scoping,
    symbols: HashSet<SymbolId>,
}

impl<'a> Visit<'a> for RootReads<'_> {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let Some(id) = it.reference_id.get() else { return };
        let reference = self.scoping.get_reference(id);
        if let Some(symbol) = reference.symbol_id().filter(|_| reference.is_value()) {
            if self.scoping.symbol_scope_id(symbol) == self.scoping.root_scope_id() {
                self.symbols.insert(symbol);
            }
        }
    }
}

/// `source` with every top-level statement blanked that the exports named in
/// `wanted` don't need: what declares them, what that reads, and the statements
/// that act on any of it. Blanks keep line numbers as they were.
fn keep_exports(source: &str, source_type: SourceType, wanted: &BTreeSet<String>) -> String {
    struct Item {
        span: Span,
        declares: Vec<SymbolId>,
        reads: HashSet<SymbolId>,
        /// Neither a declaration, an import nor an export: run for its effect.
        effect: bool,
        keep: bool,
    }
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, source_type).parse();
    let program = &parsed.program;
    let scoping = oxc_semantic::SemanticBuilder::new().build(program).semantic.into_scoping();
    let root_symbol = |name: &str| scoping.get_binding(scoping.root_scope_id(), name.into());
    let mut items: Vec<Item> = Vec::new();
    // `export { local as name }`, written again at the end for the wanted names.
    let mut renamed: Vec<(String, String)> = Vec::new();
    let mut needed: HashSet<SymbolId> = HashSet::new();
    for stmt in &program.body {
        let mut item = Item {
            span: stmt.span(),
            declares: Vec::new(),
            reads: HashSet::new(),
            effect: false,
            keep: false,
        };
        match stmt {
            Statement::ImportDeclaration(import) => {
                for spec in import.specifiers.iter().flatten() {
                    item.declares.extend(spec.local().symbol_id.get());
                }
            }
            Statement::ExportFromDeclaration(export) => {
                item.keep =
                    export.specifiers.iter().any(|s| wanted.contains(s.exported.name().as_str()));
            }
            Statement::ExportAllDeclaration(export) => item.keep = !export.export_kind.is_type(),
            Statement::ExportNamedDeclaration(export) => {
                for s in &export.specifiers {
                    let name = s.exported.name().to_string();
                    if wanted.contains(&name) {
                        let local = s.local.name().to_string();
                        needed.extend(root_symbol(&local));
                        renamed.push((local, name));
                    }
                }
            }
            Statement::ExportDeclaration(export) => {
                for name in declared_names(&export.declaration) {
                    let symbol = root_symbol(&name);
                    item.declares.extend(symbol);
                    if wanted.contains(&name) {
                        needed.extend(symbol);
                    }
                }
            }
            // The package's default is its native view.
            Statement::ExportDefaultDeclaration(_) => {}
            other => match other.as_declaration() {
                Some(decl) => {
                    item.declares
                        .extend(declared_names(decl).iter().filter_map(|name| root_symbol(name)));
                }
                None => item.effect = true,
            },
        }
        let mut reads = RootReads { scoping: &scoping, symbols: HashSet::new() };
        reads.visit_statement(stmt);
        item.reads = reads.symbols;
        items.push(item);
    }
    loop {
        let mut changed = false;
        for item in &mut items {
            let wanted = item.keep
                || item.declares.iter().any(|s| needed.contains(s))
                || (item.effect && item.reads.iter().any(|s| needed.contains(s)));
            if wanted {
                item.keep = true;
                for symbol in &item.reads {
                    changed |= needed.insert(*symbol);
                }
            }
        }
        if !changed {
            break;
        }
    }
    let mut out = String::with_capacity(source.len());
    let mut at = 0;
    for item in items.iter().filter(|item| !item.keep) {
        let (start, end) = (item.span.start as usize, item.span.end as usize);
        out.push_str(&source[at..start]);
        out.extend(source[start..end].chars().map(|c| if c == '\n' { '\n' } else { ' ' }));
        at = end;
    }
    out.push_str(&source[at..]);
    for (local, name) in renamed {
        out.push_str(&format!("\nexport {{ {local} as {name} }};"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const GLOBAL: &str = "__rules__";

    fn bundle(files: &[(&str, &str)]) -> Result<String, String> {
        let files =
            files.iter().map(|(p, s)| (PathBuf::from(p), s.to_string())).collect::<HashMap<_, _>>();
        let mut sink = DiagnosticSink::new();
        bundle_script(
            Path::new("src/game/game.ts"),
            Some(Path::new("src")),
            GLOBAL,
            &MemoryFileResolver::new(files),
            &mut sink,
        )
        .map_err(|e| e.describe(&sink))
    }

    /// `expr` after running the bundled script in Boa, with `rules` bound to
    /// the global it set.
    fn run(files: &[(&str, &str)], expr: &str) -> String {
        let js = bundle(files).unwrap_or_else(|e| panic!("{e}"));
        let mut context = boa_engine::Context::default();
        let text = format!("{js}\nconst rules = globalThis.{GLOBAL};\nString({expr})");
        context
            .eval(boa_engine::Source::from_bytes(&text))
            .unwrap_or_else(|e| panic!("{e}\n{text}"))
            .to_string(&mut context)
            .expect("a string")
            .to_std_string_escaped()
    }

    fn register_package(component: &str, name: &str, module: &str) -> PathBuf {
        aether_web_ssr::native_views::register_native_view_schema(
            component,
            &serde_json::json!({"name": name}),
        );
        let app = std::env::temp_dir()
            .join(format!("aether_standalone_{component}_{}", std::process::id()));
        std::fs::create_dir_all(app.join("pkg")).expect("a folder");
        std::fs::write(app.join("pkg/kit.tsx"), module).expect("the module");
        let lock = serde_json::json!({
            "packages": {name: {"component": component, "module": "pkg/kit.tsx"}}
        });
        std::fs::write(app.join("aether.lock.json"), lock.to_string()).expect("the lockfile");
        app
    }

    fn bundle_in(app: &Path, entry: &str) -> Result<String, String> {
        let path = app.join("src/game.ts");
        let files = HashMap::from([(path.clone(), entry.to_string())]);
        let mut sink = DiagnosticSink::new();
        bundle_script(
            &path,
            Some(&app.join("src")),
            GLOBAL,
            &MemoryFileResolver::new(files),
            &mut sink,
        )
        .map_err(|e| e.describe(&sink))
    }

    #[test]
    fn a_module_and_its_imports_become_one_script() {
        let files = [
            (
                "src/game/game.ts",
                "import { clamp, type Range } from './math';\n\
                 import { Point } from './types';\n\
                 import * as math from './math';\n\
                 interface State { at: Point; hits: number }\n\
                 let hits = 0;\n\
                 class Ship { private x = 1; move(by: number): number { return (this.x += by); } }\n\
                 export const range: Range = { min: 0, max: 10 };\n\
                 export default {\n\
                   step(s: State): State { hits += 1; return { ...s, hits } as State; },\n\
                   clamp: (v: number) => clamp(v, range) + math.ONE,\n\
                   ship: new Ship(),\n\
                 } satisfies Record<string, unknown>;\n",
            ),
            (
                "src/game/math.ts",
                "export type Range = { min: number; max: number };\n\
                 export const ONE = 1;\n\
                 export function clamp(v: number, r: Range): number {\n\
                   return Math.min(r.max, Math.max(r.min, v));\n\
                 }\n",
            ),
            ("src/game/types.ts", "export interface Point { x: number; y: number }\n"),
        ];
        assert_eq!(run(&files, "rules.clamp(99)"), "11");
        assert_eq!(run(&files, "(rules.step({}), rules.step({}).hits)"), "2");
        assert_eq!(run(&files, "rules.ship.move(4)"), "5");
        // Only the global it was asked for is set.
        assert_eq!(
            run(&files, "typeof globalThis.Aether + typeof globalThis.clamp"),
            "undefinedundefined"
        );
    }

    #[test]
    fn the_default_export_can_be_a_re_export() {
        let files = [
            ("src/game/game.ts", "export { rules as default } from './rules';"),
            ("src/game/rules.ts", "export const rules = { lives: 3 };"),
        ];
        assert_eq!(run(&files, "rules.lives"), "3");
    }

    #[test]
    fn a_missing_default_export_is_reported() {
        let err = bundle(&[("src/game/game.ts", "export const rules = 1;")]).unwrap_err();
        assert!(
            err.contains("src/game/game.ts:1:1 - Missing Default Export: 'src/game/game.ts' has no default export"),
            "{err}"
        );
        assert!(err.contains("globalThis.__rules__"), "{err}");
    }

    #[test]
    fn findings_name_the_file_and_line() {
        for (files, expected) in [
            (
                vec![("src/game/game.ts", "\nexport default {;")],
                "[AE1001]: src/game/game.ts:2:17",
            ),
            (
                vec![("src/game/game.ts", "import a from './gone';\nexport default a;")],
                "[AE1062]: src/game/game.ts:1:1",
            ),
            (
                vec![("src/game/game.ts", "import a from '../../x';\nexport default a;")],
                "[AE1061]: src/game/game.ts:1:1",
            ),
            (
                vec![("src/game/game.ts", "import a from 'lodash';\nexport default a;")],
                "[AE1004]: src/game/game.ts:1:1",
            ),
            (
                vec![
                    ("src/game/game.ts", "import { b } from './a';\nexport default b;"),
                    ("src/game/a.ts", "export const a = 1;"),
                ],
                "src/game/game.ts:1:10 - Unresolved Import: './a' has no export named `b`.",
            ),
            (
                vec![
                    ("src/game/game.ts", "import { a } from './a';\nexport default a;"),
                    ("src/game/a.ts", "export const a = 1;\nenum Kind { A }\n"),
                ],
                "src/game/a.ts:2:1 - Unsupported Construct in Script: `enum` is not supported.",
            ),
            (
                vec![
                    ("src/game/game.ts", "import { a } from './a';\nexport default a;"),
                    ("src/game/a.ts", "import b from './game';\nexport const a = b;"),
                ],
                "src/game/a.ts:1:1 - Circular Import: Circular import: game/game.ts -> game/a.ts -> game/game.ts.",
            ),
        ] {
            let err = bundle(&files).unwrap_err();
            assert!(err.contains(expected), "want {expected}\ngot {err}");
        }
    }

    #[test]
    fn a_packages_module_gives_only_what_the_script_uses() {
        let app = register_package(
            "StandaloneKit",
            "@acme/standalone-kit",
            "// A comment with an accent: é.\n\
             const defaults = { lives: 3 };\n\
             defaults.lives += 1;\n\
             function define(g: object) { return { ...defaults, ...g }; }\n\
             export { define as defineGame };\n\
             export function useGame() { const [s] = useState(0); return s; }\n\
             export function Hud() { return <Text>hud</Text>; }\n\
             export const broken = 1 as number;\n",
        );
        let js = bundle_in(
            &app,
            "import { defineGame, type Rules, GameState } from '@acme/standalone-kit';\n\
             const start: GameState = { level: 2 };\n\
             export default defineGame(start);\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(!js.contains("useState") && !js.contains("hud") && !js.contains("broken"), "{js}");
        let mut context = boa_engine::Context::default();
        let result = context
            .eval(boa_engine::Source::from_bytes(&format!(
                "{js}\nJSON.stringify(globalThis.{GLOBAL})"
            )))
            .expect("runs");
        let result = result.to_string(&mut context).expect("a string").to_std_string_escaped();
        assert_eq!(result, r#"{"lives":4,"level":2}"#);

        let err = bundle_in(
            &app,
            "import { defineGme, StandaloneKit } from '@acme/standalone-kit';\n\
             export default [defineGme, StandaloneKit];\n",
        )
        .unwrap_err();
        assert!(
            err.contains("has no export named `defineGme`; it exports `StandaloneKit`, `Hud`, `broken`, `defineGame` and `useGame`."),
            "{err}"
        );
        assert!(err.contains("`StandaloneKit` is the native view of"), "{err}");

        // What is refused inside the package is reported at its own line.
        let err =
            bundle_in(&app, "import { Hud } from '@acme/standalone-kit';\nexport default Hud;\n")
                .unwrap_err();
        assert!(
            err.contains("pkg/kit.tsx:7:32 - Unsupported Construct in Script: JSX syntax"),
            "{err}"
        );
        let _ = std::fs::remove_dir_all(&app);
    }
}

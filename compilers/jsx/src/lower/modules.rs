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

//! The module graph (plan item 3.1): the route and every file it reaches
//! through relative imports, each parsed once, under the same limits as the
//! route, and resolved with `oxc_semantic` in its own right.
//!
//! `process_import_declaration` resolves one `import` of one module against
//! the source root (never reading outside it), parses the file it names if
//! the graph does not have it yet and, before binding anything, processes
//! *that* module's imports the same way -- a depth-first walk in source
//! order, so `Route -> A -> B` resolves and `<B>` inside `A` is `A`'s to
//! use. A module already in the graph (a diamond, or an import cycle) is
//! linked, not re-parsed: a cycle between files is legal JavaScript, and
//! the two things it could do to this compiler -- a component that reaches
//! itself, a constant defined through itself -- are caught where they
//! happen (AE1057, the lowering budget).
//!
//! Every module keeps its own scope: the functions it declares
//! (`ModuleFunctions`) and what its own import specifiers bound
//! (`ImportedName`), under their local names. A component is lowered in
//! the scope of the module that declares it (`Lowerer::enter_module`),
//! with that file's line index and source text behind its diagnostics; a
//! tag it writes resolves there and nowhere else.

use super::*;

/// Index of a module in [`Lowerer::modules`]. The route is
/// [`ModuleId::ROUTE`]; every other module is numbered in the order it was
/// first reached, depth first along the imports in source order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) struct ModuleId(pub(crate) u32);

impl ModuleId {
    /// The file being compiled.
    pub(crate) const ROUTE: ModuleId = ModuleId(0);

    #[inline]
    pub(crate) fn index(self) -> usize {
        self.0 as usize
    }
}

/// One parsed file of the compile: the route, or a module a relative import
/// reached. Everything a component of the file needs to be lowered in the
/// file's own scope is here.
pub(super) struct Module<'a> {
    /// The route's path as the caller gave it; an imported module's,
    /// lexically normalized (the graph's key, so `./a` and `./x/../a` are
    /// one module).
    pub(super) path: PathBuf,
    pub(super) source: &'a str,
    pub(super) program: &'a Program<'a>,
    /// Line and column resolution for this file's spans. Built lazily.
    pub(super) line_index: LineIndex<'a>,
    /// Scopes and symbols of this file: every `IdentifierReference` and
    /// `BindingIdentifier` of `program` is annotated with an id into it.
    pub(super) scoping: ModuleScoping<'a>,
    /// What the compiler knows about each symbol of `scoping` (plan item
    /// 3.2). See `lower/symbols.rs`.
    pub(super) symbols: ModuleSymbols<'a>,
    /// The functions this file declares and exports.
    pub(super) functions: ModuleFunctions<'a>,
    /// Every capitalized tag written in this file. With the JSX-in-body
    /// test, what decides which of its functions are components (1.14; see
    /// `components::is_component_declaration`).
    pub(super) tags: HashSet<&'a str>,
    /// What each of this file's import specifiers bound, by local name.
    pub(super) imports: HashMap<&'a str, ImportedName<'a>>,
    /// Every function a module *this file imports* declares, by declared
    /// name, with how this file could reach it -- the wording for a tag that
    /// names one without having imported it.
    pub(super) module_names: HashMap<&'a str, ModuleName<'a>>,
    /// The declaration each of this file's import specifiers binds, when it
    /// is a top-level declaration of a module of the graph: the local
    /// symbol -> (module, symbol) it stands for. What lets the script
    /// module name an imported helper by the declaration it is, whatever
    /// the import calls it (`import { fmt as fmtA }`), and hoist it on
    /// demand (`components::demand_declaration`).
    pub(super) import_targets: HashMap<SymbolId, (ModuleId, SymbolId)>,
    /// Exported name (including `"default"`) -> `(func, defining_module)` for
    /// every callable this module exports directly or re-exports.
    pub(super) exported_callables: HashMap<&'a str, (&'a Function<'a>, ModuleId)>,
    /// Exported name (including `"default"`) -> `(defining_module, symbol)` for
    /// every binding (callable or value) this module exports directly or
    /// re-exports.
    pub(super) export_targets: HashMap<&'a str, (ModuleId, SymbolId)>,
    /// Exported namespace name -> target `ModuleId` (`export * as ns from './mod'`).
    pub(super) exported_namespaces: HashMap<&'a str, ModuleId>,
    /// Re-export source string -> resolved `ModuleId` (`export ... from '...'`).
    pub(super) reexport_modules: HashMap<&'a str, ModuleId>,
    /// The defaults of assets this file re-exports directly, by exported
    /// name (`export { default as Logo } from './logo.png'`).
    pub(super) asset_reexports: HashMap<&'a str, AssetExport>,
    /// Every asset this file exports, by exported name: its direct asset
    /// re-exports, the image and JSON imports it exports itself
    /// (`export { logo }`), and the asset exports of the modules it
    /// re-exports from. Finalized with the other export tables.
    pub(super) asset_exports: HashMap<&'a str, AssetExport>,
    /// The root scope body of this module in `self.scope.bodies`, used as the
    /// `View::body` when evaluating module-level constants and helpers of this
    /// module.
    pub(super) root_body: BodyId,
    /// The modules of the graph this file imports, in source order: the
    /// edges the script module's declarations are ordered by, dependencies
    /// first, as ES modules evaluate.
    pub(super) imported_modules: Vec<ModuleId>,
}

impl<'a> Module<'a> {
    /// Whether `symbol` is a top-level symbol of this module (either declared
    /// in the root scope of `scoping` or the synthetic anonymous `default`
    /// export slot).
    #[inline]
    pub(super) fn is_root_symbol(&self, symbol: SymbolId) -> bool {
        symbol == self.symbols.default_symbol()
            || self.scoping.symbol_scope_id(symbol) == self.scoping.root_scope_id()
    }
}

/// What one import specifier bound in the importing file.
#[derive(Clone)]
pub(super) struct ImportedName<'a> {
    /// The import source as the file wrote it (`./Header`, `react-native`).
    pub(super) source: &'a str,
    pub(super) kind: ImportKind<'a>,
}

#[derive(Clone)]
pub(super) enum ImportKind<'a> {
    /// A function declaration a module of the graph exports: inlinable.
    Component { func: &'a Function<'a>, module: ModuleId },
    /// A native view package or resolved local native view directory, carrying
    /// its canonical `custom_type` component name.
    NativeView(&'a str),
    /// A module of the graph that exports nothing of that name as a
    /// function declaration; the reason words the diagnostic.
    Unresolved(UnresolvedImport),
    /// An image asset.
    Image,
    /// A project module whose path failed resolution (`AE1061` or `AE1062`
    /// already reported as an error): under `Permissive`, a tag naming this
    /// import recovers as a `NodeType::Custom` placeholder.
    FailedModule,
    /// Anything else -- a package, a namespace import, a `.json` file, or a
    /// stylesheet: bound to nothing the compiler inlines.
    Opaque,
}

/// What a project module specifier names, once [`Lowerer::load_project_module`]
/// has resolved (and, for a script, loaded) it.
pub(super) enum ModuleSource {
    /// A script module of the graph.
    Script(ModuleId),
    /// A local native view package directory or HTML template resolved on disk
    /// inside `import_root`, exporting `component` and, when its manifest
    /// has a `module`, what that file exports.
    NativeView { component: String, module: Option<PathBuf> },
    /// A `.json` file inside the source root, not read yet.
    Json(PathBuf),
    /// An image inside the source root; never read.
    Image(PathBuf),
    /// Any other file inside the source root (a stylesheet): binds nothing.
    Other(PathBuf),
    /// Provided by the client shell (a framework or registered native view package).
    Shell,
    /// A project module path that failed resolution (`AE1061` outside root or
    /// `AE1062` not found) -- already reported as an error.
    FailedProject,
    /// A forbidden bare npm package (`AE1004`) -- already reported.
    Unresolved,
}

/// Which names a re-export statement takes from its source
/// ([`Lowerer::load_reexport_module`]).
#[derive(Clone, Copy)]
pub(super) enum ReexportNames<'a> {
    /// `export { a, default as b } from './x'`.
    Named(&'a [ExportSpecifier<'a>]),
    /// `export * from './x'`.
    Star,
    /// `export * as ns from './x'`.
    StarAs,
}

/// An asset a module exports under some name: what an importer of that
/// name binds, as if it had imported the asset itself.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum AssetExport {
    /// An image, by the source its importers bind (`image_source_url`).
    Image(String),
    /// A native view component (`custom_type`), re-exported through a barrel.
    NativeView(String),
    /// A JSON file's default, not read yet: the importer seeds the state
    /// key it binds with it.
    Json(PathBuf),
    /// A JSON file the exporting module imported itself, which seeded the
    /// state key named here.
    State(String),
}

/// Whether the import source `src` names an image asset.
pub(super) fn is_image_specifier(src: &str) -> bool {
    let lower = src.to_lowercase();
    [".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg", ".avif", ".ico"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

/// Whether `name`, imported from a package, is its native view: the component's
/// name or the default export.
pub(crate) fn is_package_component(name: &str, component: &str) -> bool {
    name == component || name == "default"
}

/// "`A`, `b` and `c`", for a diagnostic.
pub(crate) fn quoted_names(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|n| format!("`{n}`")).collect();
    match quoted.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        Some((last, _)) => last.clone(),
        None => "nothing".to_owned(),
    }
}

/// Where the app's `aether.lock.json` can be for a compile rooted at
/// `import_root`: the root, or the app around its `src/`.
pub(crate) fn app_dirs_of(import_root: &Path) -> Vec<&Path> {
    if import_root.as_os_str().is_empty() {
        return Vec::new();
    }
    let mut dirs = vec![import_root];
    dirs.extend(import_root.parent().filter(|_| import_root.ends_with("src")));
    dirs
}

/// The module graph (plan item 3.1) and how it is read.
pub(super) struct ModuleGraph<'a> {
    /// Answers the route's relative imports; nothing is read until an import
    /// asks for it.
    pub(super) resolver: &'a dyn FileResolver,
    /// The directory no relative import of this compile may resolve outside
    /// of ([`import_root`]). Checked before anything is read, for every
    /// resolver alike.
    pub(super) import_root: PathBuf,
    /// The route's text, until `compile_program` registers it as the first
    /// module; every span after that resolves against the current module's
    /// own index (`Module::line_index`).
    pub(super) route_source: &'a str,
    /// The route first, then every file a relative import reached, in
    /// depth-first source order.
    pub(super) modules: Vec<Module<'a>>,
    /// Normalized path -> module, so a file imported twice is one module.
    pub(super) by_path: HashMap<PathBuf, ModuleId>,
    /// Lazily loaded `tsconfig.json` `baseUrl` and `paths` mappings for
    /// non-relative project specifiers.
    pub(super) tsconfig: Option<crate::resolver::TsConfigPaths>,
    /// The modules of [`CompileOptions::component_libraries`], loaded before
    /// the route's statements are walked (`Lowerer::load_component_libraries`).
    pub(super) libraries: Vec<ModuleId>,
}

impl<'a> Lowerer<'a> {
    /// The module being compiled: the route, or the module of the component
    /// being inlined.
    #[inline]
    pub(super) fn module(&self) -> &Module<'a> {
        &self.graph.modules[self.walk.module.index()]
    }

    /// Makes `id` the current module and returns the one it replaces, for
    /// the caller to restore.
    pub(super) fn enter_module(&mut self, id: ModuleId) -> ModuleId {
        let previous = self.walk.module;
        if id != previous {
            self.walk.module = id;
            self.walk.file_path = self.graph.modules[id.index()].path.clone();
        }
        previous
    }

    /// Adds a parsed file to the graph: resolves its names with
    /// `oxc_semantic` and indexes its functions. `program` is already within
    /// the limits.
    pub(super) fn register_module(
        &mut self,
        path: PathBuf,
        source: &'a str,
        program: &'a Program<'a>,
    ) -> ModuleId {
        let scoping = oxc_semantic::SemanticBuilder::new().build(program).semantic.into_scoping();
        let root_scope = scoping.root_scope_id();
        let symbols = ModuleSymbols::new(&scoping);
        let default_symbol = symbols.default_symbol();
        let tags = components::jsx_tag_names(program);
        let functions = ModuleFunctions::collect(program, self.allocator, default_symbol);
        let id = ModuleId(self.graph.modules.len() as u32);
        let root_body = BodyId::new(self.scope.bodies.len());
        self.scope.bodies.push(Body {
            module: id,
            scope: root_scope,
            parent: View::default(),
            params: None,
            lexical_parent: None,
            active_frame: None,
        });
        self.graph.by_path.insert(normalize_lexically(&path), id);
        self.graph.modules.push(Module {
            path,
            source,
            program,
            line_index: LineIndex::new(source),
            scoping: ModuleScoping::Owned(scoping),
            symbols,
            functions,
            tags,
            imports: HashMap::new(),
            module_names: HashMap::new(),
            import_targets: HashMap::new(),
            exported_callables: HashMap::new(),
            export_targets: HashMap::new(),
            exported_namespaces: HashMap::new(),
            reexport_modules: HashMap::new(),
            asset_reexports: HashMap::new(),
            asset_exports: HashMap::new(),
            root_body,
            imported_modules: Vec::new(),
        });
        id
    }

    /// The source of the image asset `name` imports in the current module,
    /// if that is what `name` is.
    pub(super) fn image_import(&self, name: &str) -> Option<&'a str> {
        match self.module().imports.get(name) {
            Some(ImportedName { source, kind: ImportKind::Image }) => Some(*source),
            _ => None,
        }
    }

    /// Loads the configured component libraries
    /// ([`CompileOptions::component_libraries`]) as modules of the graph. A
    /// specifier written from the source root (`./components/ui`) is resolved
    /// from the root whichever file uses it; one that cannot be read is
    /// reported as an import of the route would be.
    pub(super) fn load_component_libraries(&mut self) -> Result<(), CompileError> {
        let specs = self.opts.component_libraries.clone();
        for spec in specs {
            let spec = spec.trim();
            if spec.is_empty() {
                continue;
            }
            let rooted = match spec.strip_prefix("./") {
                Some(rest) => format!("/{rest}"),
                None => spec.to_owned(),
            };
            let rooted: &'a str = self.allocator.alloc_str(&rooted);
            let previous = self.enter_module(ModuleId::ROUTE);
            let loaded = self.load_project_module(Span::empty(0), rooted, ModuleId::ROUTE);
            self.enter_module(previous);
            if let ModuleSource::Script(id) = loaded? {
                if !self.graph.libraries.contains(&id) {
                    self.graph.libraries.push(id);
                }
                let route = &mut self.graph.modules[ModuleId::ROUTE.index()];
                if !route.imported_modules.contains(&id) {
                    route.imported_modules.push(id);
                }
            }
        }
        Ok(())
    }

    /// The component a configured library exports as `tag_name`, for a tag
    /// of `module` that names nothing the module declares or imports: the
    /// one library that exports it (none when two do), and never a library
    /// for its own tags.
    pub(super) fn library_component(
        &self,
        module: ModuleId,
        tag_name: &str,
    ) -> Option<(&'a Function<'a>, ModuleId)> {
        if self.graph.libraries.contains(&module) {
            return None;
        }
        let mut found = self
            .graph
            .libraries
            .iter()
            .filter_map(|lib| self.graph.modules[lib.index()].exported_callables.get(tag_name));
        let first = found.next().copied()?;
        if found.next().is_some() {
            return None;
        }
        Some(first)
    }

    /// The configured libraries that export `tag_name`, by path, for the
    /// diagnostic of a tag two of them export.
    pub(super) fn libraries_exporting(&self, tag_name: &str) -> Vec<String> {
        self.graph
            .libraries
            .iter()
            .filter(|lib| self.graph.modules[lib.index()].exported_callables.contains_key(tag_name))
            .map(|lib| self.graph.modules[lib.index()].path.display().to_string())
            .collect()
    }

    /// Processes every import and re-export of module `id`, in source order,
    /// as that module -- its path and line index behind the diagnostics --
    /// finalizes its export tables, and restores the module that was current.
    pub(super) fn process_module_imports(&mut self, id: ModuleId) -> Result<(), CompileError> {
        let program = self.graph.modules[id.index()].program;
        let previous = self.enter_module(id);
        let mut result = Ok(());
        for statement in &program.body {
            let step = match statement {
                Statement::ImportDeclaration(import_decl) => {
                    self.process_import_declaration(import_decl, id)
                }
                Statement::ExportFromDeclaration(export_from)
                    if !crate::resolver::is_type_only_reexport(export_from) =>
                {
                    self.load_reexport_module(
                        export_from.span,
                        export_from.source.value.as_str(),
                        id,
                        ReexportNames::Named(&export_from.specifiers),
                    )
                }
                Statement::ExportAllDeclaration(export_all)
                    if !export_all.export_kind.is_type() =>
                {
                    self.load_reexport_module(
                        export_all.span,
                        export_all.source.value.as_str(),
                        id,
                        if export_all.exported.is_some() {
                            ReexportNames::StarAs
                        } else {
                            ReexportNames::Star
                        },
                    )
                }
                _ => Ok(()),
            };
            if let Err(error) = step {
                result = Err(error);
                break;
            }
        }
        if result.is_ok() {
            self.finalize_module_exports(id);
        }
        self.enter_module(previous);
        result
    }
}

/// The functions one imported module declares, and which of them it exports.
///
/// Function declarations and top-level `const` components (arrow functions,
/// function expressions, `React.memo(...)`, and `forwardRef(...)`) can be
/// inlined as components. `declared` is wider on purpose: it is the scope a
/// component of this module resolves its own tags in, where a private helper
/// component is perfectly good -- while from any other file the same name is
/// unknown.
#[derive(Clone, Default)]
pub(super) struct ModuleFunctions<'a> {
    /// `export default function ...`, `export default () => ...`, or
    /// `export default Name` naming a declared component/function.
    pub(super) default: Option<&'a Function<'a>>,
    /// Export name -> function, from `export function ...`,
    /// `export const Name = () => ...`, and `export { local as name }`.
    pub(super) exported: HashMap<&'a str, &'a Function<'a>>,
    /// Every top-level function or `const` component by its declared name,
    /// exported or not.
    pub(super) declared: HashMap<&'a str, &'a Function<'a>>,
    /// Names exported as something other than a function or component
    /// (`export const TAX = 0.08`, `export class ...`). Only consulted to
    /// word the diagnostic for an import that binds no component.
    pub(super) exported_values: HashSet<&'a str>,
    /// Whether the default export is such a value rather than a function.
    pub(super) default_is_value: bool,
}

pub(super) fn is_memo_or_forward_ref_call(call: &CallExpression<'_>) -> bool {
    match call.callee.get_inner_expression() {
        Expression::Identifier(id) => matches!(id.name.as_str(), "memo" | "forwardRef"),
        Expression::StaticMemberExpression(mem) => {
            matches!(mem.object.get_inner_expression(), Expression::Identifier(obj) if obj.name == "React")
                && matches!(mem.property.name.as_str(), "memo" | "forwardRef")
        }
        _ => false,
    }
}

pub(super) fn is_use_callback_call(call: &CallExpression<'_>) -> bool {
    match call.callee.get_inner_expression() {
        Expression::Identifier(id) => id.name.as_str() == "useCallback",
        Expression::StaticMemberExpression(mem) => {
            matches!(mem.object.get_inner_expression(), Expression::Identifier(obj) if obj.name == "React")
                && mem.property.name.as_str() == "useCallback"
        }
        _ => false,
    }
}

pub(super) fn unwrap_callable_expr<'a>(mut expr: &'a Expression<'a>) -> (&'a Expression<'a>, bool) {
    let mut wrapped = false;
    loop {
        match expr {
            Expression::ParenthesizedExpression(p) => expr = &p.expression,
            Expression::TSAsExpression(ts) => expr = &ts.expression,
            Expression::TSSatisfiesExpression(ts) => expr = &ts.expression,
            Expression::TSTypeAssertion(ts) => expr = &ts.expression,
            Expression::TSNonNullExpression(ts) => expr = &ts.expression,
            Expression::CallExpression(call) if is_memo_or_forward_ref_call(call) => {
                if let Some(first) = call.arguments.first().and_then(|a| a.as_expression()) {
                    wrapped = true;
                    expr = first;
                } else {
                    return (expr, wrapped);
                }
            }
            _ => return (expr, wrapped),
        }
    }
}

pub(super) fn unwrap_component_init_expr<'a>(
    mut expr: &'a Expression<'a>,
) -> (&'a Expression<'a>, bool) {
    let mut wrapped = false;
    loop {
        match expr {
            Expression::ParenthesizedExpression(p) => expr = &p.expression,
            Expression::TSAsExpression(ts) => expr = &ts.expression,
            Expression::TSSatisfiesExpression(ts) => expr = &ts.expression,
            Expression::TSTypeAssertion(ts) => expr = &ts.expression,
            Expression::TSNonNullExpression(ts) => expr = &ts.expression,
            Expression::CallExpression(call)
                if is_memo_or_forward_ref_call(call) || is_use_callback_call(call) =>
            {
                if let Some(first) = call.arguments.first().and_then(|a| a.as_expression()) {
                    wrapped = true;
                    expr = first;
                } else {
                    return (expr, wrapped);
                }
            }
            _ => return (expr, wrapped),
        }
    }
}

pub(super) fn arrow_to_function<'a>(
    arrow: &'a ArrowFunctionExpression<'a>,
    id: Option<BindingIdentifier<'a>>,
    allocator: &'a oxc_allocator::Allocator,
) -> &'a Function<'a> {
    let builder = AstBuilder::new(allocator);
    let body = if let Some(fb) = arrow.body.as_function_body() {
        oxc_allocator::Box::new_in(fb.clone_in_with_semantic_ids(allocator), &builder)
    } else if let Some(expr) = arrow.body.as_expression() {
        let ret = Statement::new_return_statement(
            expr.span(),
            Some(expr.clone_in_with_semantic_ids(allocator)),
            &builder,
        );
        let mut stmts = oxc_allocator::Vec::with_capacity_in(1, &builder);
        stmts.push(ret);
        FunctionBody::boxed(
            arrow.body.span(),
            oxc_allocator::Vec::new_in(&builder),
            stmts,
            &builder,
        )
    } else {
        FunctionBody::boxed(
            arrow.body.span(),
            oxc_allocator::Vec::new_in(&builder),
            oxc_allocator::Vec::new_in(&builder),
            &builder,
        )
    };
    let func = Function::new(
        arrow.span,
        FunctionType::FunctionDeclaration,
        id,
        false,
        arrow.r#async,
        false,
        arrow.type_parameters.clone_in_with_semantic_ids(allocator),
        None,
        arrow.params.clone_in_with_semantic_ids(allocator),
        arrow.return_type.clone_in_with_semantic_ids(allocator),
        Some(body),
        &builder,
    );
    func.scope_id.set(arrow.scope_id.get());
    allocator.alloc(func)
}

pub(super) fn synthetic_default_id<'a>(
    span: Span,
    default_symbol: SymbolId,
    allocator: &'a oxc_allocator::Allocator,
) -> BindingIdentifier<'a> {
    let builder = AstBuilder::new(allocator);
    let id = BindingIdentifier::new(span, "default_export", &builder);
    id.symbol_id.set(Some(default_symbol));
    id
}

/// Turns a `const`/default-export initializer that is a function -- an arrow
/// or function expression, possibly wrapped in `memo`/`forwardRef` or TS
/// casts, or a wrapped reference to an already declared function -- into a
/// function declaration named `id`. Components and plain helpers alike.
fn synthesize_declared_function<'a>(
    expr: &'a Expression<'a>,
    id: BindingIdentifier<'a>,
    declared: &HashMap<&'a str, &'a Function<'a>>,
    allocator: &'a oxc_allocator::Allocator,
) -> Option<&'a Function<'a>> {
    let (inner, wrapped) = unwrap_callable_expr(expr);
    match inner {
        Expression::ArrowFunctionExpression(arrow) => {
            Some(arrow_to_function(arrow, Some(id), allocator))
        }
        Expression::FunctionExpression(func) => {
            let mut copy = func.as_ref().clone_in_with_semantic_ids(allocator);
            copy.r#type = FunctionType::FunctionDeclaration;
            copy.id = Some(id);
            Some(allocator.alloc(copy))
        }
        Expression::Identifier(ident) if wrapped => {
            let target = *declared.get(ident.name.as_str())?;
            let mut copy = target.clone_in_with_semantic_ids(allocator);
            copy.id = Some(id);
            Some(allocator.alloc(copy))
        }
        _ => None,
    }
}

impl<'a> ModuleFunctions<'a> {
    /// Reads the module's top-level functions and exports. Two passes,
    /// because `export default Name` and `export { Name }` may precede the
    /// function they name.
    fn collect(
        program: &'a Program<'a>,
        allocator: &'a oxc_allocator::Allocator,
        default_symbol: SymbolId,
    ) -> Self {
        let mut module = Self::default();
        for statement in &program.body {
            match statement {
                Statement::FunctionDeclaration(func) => {
                    if let Some(id) = &func.id {
                        module.declared.insert(id.name.as_str(), func.as_ref());
                    }
                }
                Statement::VariableDeclaration(var_decl)
                    if var_decl.kind == VariableDeclarationKind::Const =>
                {
                    for declarator in &var_decl.declarations {
                        if let (BindingPattern::BindingIdentifier(id), Some(init)) =
                            (&declarator.id, &declarator.init)
                        {
                            if let Some(func) = synthesize_declared_function(
                                init,
                                id.as_ref().clone_in_with_semantic_ids(allocator),
                                &module.declared,
                                allocator,
                            ) {
                                module.declared.insert(id.name.as_str(), func);
                            }
                        }
                    }
                }
                Statement::ExportDefaultDeclaration(export) => {
                    if let ExportDefaultDeclarationKind::FunctionDeclaration(func) =
                        &export.declaration
                    {
                        if let Some(id) = &func.id {
                            let func: &'a Function<'a> = func.as_ref();
                            module.default = Some(func);
                            module.declared.insert(id.name.as_str(), func);
                        } else {
                            let mut copy = func.as_ref().clone_in_with_semantic_ids(allocator);
                            copy.id =
                                Some(synthetic_default_id(func.span, default_symbol, allocator));
                            module.default = Some(allocator.alloc(copy));
                        }
                    }
                }
                Statement::ExportDeclaration(export) => match &export.declaration {
                    Declaration::FunctionDeclaration(func) => {
                        if let Some(id) = &func.id {
                            let func: &'a Function<'a> = func.as_ref();
                            module.declared.insert(id.name.as_str(), func);
                            module.exported.insert(id.name.as_str(), func);
                        }
                    }
                    Declaration::VariableDeclaration(var_decl) => {
                        for declarator in &var_decl.declarations {
                            if let BindingPattern::BindingIdentifier(id) = &declarator.id {
                                if var_decl.kind == VariableDeclarationKind::Const {
                                    if let Some(init) = &declarator.init {
                                        if let Some(func) = synthesize_declared_function(
                                            init,
                                            id.as_ref().clone_in_with_semantic_ids(allocator),
                                            &module.declared,
                                            allocator,
                                        ) {
                                            module.declared.insert(id.name.as_str(), func);
                                            module.exported.insert(id.name.as_str(), func);
                                            continue;
                                        }
                                    }
                                }
                                module.exported_values.insert(id.name.as_str());
                            }
                        }
                    }
                    Declaration::ClassDeclaration(class) => {
                        if let Some(id) = &class.id {
                            module.exported_values.insert(id.name.as_str());
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        for statement in &program.body {
            match statement {
                Statement::ExportDefaultDeclaration(export) => match &export.declaration {
                    ExportDefaultDeclarationKind::FunctionDeclaration(_) => {}
                    ExportDefaultDeclarationKind::Identifier(id) => {
                        match module.declared.get(id.name.as_str()) {
                            Some(func) => module.default = Some(*func),
                            None => module.default_is_value = true,
                        }
                    }
                    other => {
                        if let Some(expr) = other.as_expression() {
                            if let Some(func) = synthesize_declared_function(
                                expr,
                                synthetic_default_id(export.span, default_symbol, allocator),
                                &module.declared,
                                allocator,
                            ) {
                                module.default = Some(func);
                            } else {
                                module.default_is_value = true;
                            }
                        } else {
                            module.default_is_value = true;
                        }
                    }
                },
                Statement::ExportNamedDeclaration(export) if !export.export_kind.is_type() => {
                    for specifier in &export.specifiers {
                        if specifier.export_kind.is_type() {
                            continue;
                        }
                        let exported = specifier.exported.name().as_str();
                        match module.declared.get(specifier.local.name().as_str()) {
                            Some(func) => {
                                module.exported.insert(exported, *func);
                                if exported == "default" {
                                    module.default = Some(*func);
                                }
                            }
                            None => {
                                module.exported_values.insert(exported);
                                if exported == "default" {
                                    module.default_is_value = true;
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        module
    }

    /// Whether `func` is the default export, and the name it is exported
    /// under, if any.
    fn reach(&self, func: &'a Function<'a>) -> (bool, Option<&'a str>) {
        let is_default = self.default.map_or(false, |default| std::ptr::eq(default, func));
        let exported_as = self
            .exported
            .iter()
            .filter(|(_, exported)| std::ptr::eq(**exported, func))
            .map(|(name, _)| *name)
            .min();
        (is_default, exported_as)
    }
}

enum ProjectModuleResolution {
    /// Not a local/project module specifier (e.g. a bare npm package like `lodash`, or
    /// a built-in framework / registered native view package).
    NotProjectModule,
    /// Resolved outside `import_root` (triggers AE1061 `ImportOutsideSourceRoot`).
    OutsideRoot(PathBuf),
    /// Resolved to a candidate base path inside `import_root`.
    InRoot(PathBuf),
}

impl<'a> Lowerer<'a> {
    fn ensure_tsconfig_loaded(&mut self) {
        if self.graph.tsconfig.is_some() || self.graph.import_root.as_os_str().is_empty() {
            return;
        }
        let tsconfig_path = normalize_lexically(&self.graph.import_root.join("tsconfig.json"));
        let parsed = match self.graph.resolver.read_to_string(&tsconfig_path) {
            Ok(text) => crate::resolver::TsConfigPaths::from_json_str(&text),
            Err(_) => crate::resolver::TsConfigPaths::default(),
        };
        self.graph.tsconfig = Some(parsed);
    }

    fn module_target_exists(&self, requested: &Path, is_json: bool) -> bool {
        if is_json {
            let norm = normalize_lexically(requested);
            return is_within(&norm, &self.graph.import_root)
                && self.graph.resolver.read_to_string(&norm).is_ok();
        }
        if requested.extension().is_some() {
            let norm = normalize_lexically(requested);
            return is_within(&norm, &self.graph.import_root)
                && (self.graph.by_path.contains_key(&norm)
                    || self.graph.resolver.read_to_string(&norm).is_ok());
        }
        confined_candidates(requested, &self.graph.import_root).into_iter().any(|c| {
            self.graph.by_path.contains_key(&c) || self.graph.resolver.read_to_string(&c).is_ok()
        }) || crate::resolver::confined_native_view_candidates(requested, &self.graph.import_root)
            .into_iter()
            .any(|c| self.graph.resolver.read_to_string(&c).is_ok())
    }

    fn resolve_project_module_request(
        &mut self,
        importer: ModuleId,
        src_path_str: &str,
    ) -> ProjectModuleResolution {
        if src_path_str.is_empty() {
            return ProjectModuleResolution::NotProjectModule;
        }
        if src_path_str.starts_with('.') {
            let parent_dir =
                self.graph.modules[importer.index()].path.parent().unwrap_or_else(|| Path::new(""));
            let full_child_path = normalize_lexically(&parent_dir.join(src_path_str));
            if !is_within(&full_child_path, &self.graph.import_root) {
                return ProjectModuleResolution::OutsideRoot(full_child_path);
            }
            return ProjectModuleResolution::InRoot(full_child_path);
        }
        if crate::resolver::is_builtin_allowed_module(src_path_str) {
            return ProjectModuleResolution::NotProjectModule;
        }
        self.ensure_tsconfig_loaded();
        let is_json = src_path_str.ends_with(".json");
        if let Some(tsconfig) = &self.graph.tsconfig {
            let mapped = tsconfig.match_paths(&self.graph.import_root, src_path_str);
            if let Some(first) = mapped.first().cloned() {
                // Targets are tried in order, as TypeScript does. One outside
                // the root is never probed (nor read); it is reported only
                // when no target inside the root exists.
                for target in &mapped {
                    if is_within(target, &self.graph.import_root)
                        && self.module_target_exists(target, is_json)
                    {
                        return ProjectModuleResolution::InRoot(target.clone());
                    }
                }
                if !is_within(&first, &self.graph.import_root) {
                    return ProjectModuleResolution::OutsideRoot(first);
                }
                // A bare package name (`lodash`) that a catch-all such as
                // `"*": ["src/*"]` maps to no existing file is not a project
                // module: fall through to `baseUrl` and then to the bare-npm
                // diagnostic. Aliases (`@/`, `~/`, `/`) stay project modules.
                if !crate::resolver::is_bare_package_specifier(src_path_str) {
                    return ProjectModuleResolution::InRoot(first);
                }
            }
        }
        if src_path_str.starts_with("@/") || src_path_str.starts_with("~/") {
            let rest = &src_path_str[2..];
            if rest.is_empty() {
                return ProjectModuleResolution::NotProjectModule;
            }
            let primary = normalize_lexically(&self.graph.import_root.join(rest));
            if !is_within(&primary, &self.graph.import_root) {
                return ProjectModuleResolution::OutsideRoot(primary);
            }
            if self.module_target_exists(&primary, is_json) {
                return ProjectModuleResolution::InRoot(primary);
            }
            if !self.graph.import_root.as_os_str().is_empty()
                && self.graph.import_root.file_name() != Some(std::ffi::OsStr::new("src"))
            {
                let secondary = normalize_lexically(&self.graph.import_root.join("src").join(rest));
                if is_within(&secondary, &self.graph.import_root)
                    && self.module_target_exists(&secondary, is_json)
                {
                    return ProjectModuleResolution::InRoot(secondary);
                }
            }
            return ProjectModuleResolution::InRoot(primary);
        }
        if src_path_str.starts_with('/') && !src_path_str.starts_with("//") {
            let rest = src_path_str.trim_start_matches('/');
            if rest.is_empty() {
                return ProjectModuleResolution::NotProjectModule;
            }
            let norm_raw = normalize_lexically(Path::new(src_path_str));
            let primary = if !self.graph.import_root.as_os_str().is_empty()
                && is_within(&norm_raw, &self.graph.import_root)
            {
                norm_raw
            } else {
                normalize_lexically(&self.graph.import_root.join(rest))
            };
            if !is_within(&primary, &self.graph.import_root) {
                return ProjectModuleResolution::OutsideRoot(primary);
            }
            return ProjectModuleResolution::InRoot(primary);
        }
        if let Some(base_url) = self.graph.tsconfig.as_ref().and_then(|ts| ts.base_url.clone()) {
            let base_dir = normalize_lexically(&self.graph.import_root.join(&base_url));
            if !is_within(&base_dir, &self.graph.import_root) {
                return ProjectModuleResolution::OutsideRoot(base_dir);
            }
            let candidate = normalize_lexically(&base_dir.join(src_path_str));
            if !is_within(&candidate, &self.graph.import_root) {
                return ProjectModuleResolution::OutsideRoot(candidate);
            }
            if self.module_target_exists(&candidate, is_json) {
                return ProjectModuleResolution::InRoot(candidate);
            }
        }
        ProjectModuleResolution::NotProjectModule
    }

    fn report_forbidden_module_import(&mut self, raw_span: Span, src_path_str: &str) {
        let file_path_str = self.walk.file_path.to_string_lossy();
        let msg = format!(
            "Module '{}' is not bundled in the client shell. Only 'aether', local relative files, and allowed packages are supported.",
            src_path_str
        );
        let span = self.resolve_source_span(
            raw_span.start as usize,
            (raw_span.end.saturating_sub(raw_span.start)) as usize,
        );
        self.sink.push(
            AetherDiagnostic::error_code(
                DiagnosticCode::ForbiddenModuleImport,
                &msg,
                &*file_path_str,
            )
            .with_span(span)
            .with_explanation(
                "Aether compiles standalone, self-contained packages for over-the-air execution across Web, Android, and iOS without bundling external npm `node_modules` at runtime.",
            )
            .with_suggested_fix(
                "Import from 'aether', a local project module ('./...', '@/...', or tsconfig.json `paths`), or use `import type` if only TypeScript types are needed.",
            ),
        );
    }

    /// Processes one import of module `importer`, which must be the current
    /// module. Every specifier is bound under its local name in that
    /// module's scope; a relative or project-alias script import parses the
    /// file it names (once per compile) and walks that file's imports first.
    pub(super) fn process_import_declaration(
        &mut self,
        import_decl: &'a ImportDeclaration<'a>,
        importer: ModuleId,
    ) -> Result<(), CompileError> {
        if crate::resolver::is_type_only_import(import_decl) {
            return Ok(());
        }
        let src_path_str = import_decl.source.value.as_str();
        let is_image_import = is_image_specifier(src_path_str);
        // What an image binds: its source-root path, which every client
        // resolves the same way (`image_source_url`).
        let image_source: &'a str = if is_image_import {
            self.image_import_source(import_decl.span, src_path_str, importer)
        } else {
            src_path_str
        };
        let is_i18next_import = src_path_str == "i18next" || src_path_str == "react-i18next";
        let is_aether_import = matches!(
            src_path_str,
            "aether"
                | "Aether"
                | "aetherux"
                | "aether/host"
                | "@aether/client"
                | "@aether/ui"
                | "@aetherux/client"
                | "@aetherux/react"
                | "@aetherux/react-bridge"
        );
        let native_view_pkg_comp = (!is_image_import)
            .then(|| aether_web_ssr::native_views::native_view_component_for_package(src_path_str))
            .flatten();
        if let Some(specs) = &import_decl.specifiers {
            for spec in specs {
                if let ImportDeclarationSpecifier::ImportSpecifier(s) = spec {
                    if s.import_kind.is_type() {
                        continue;
                    }
                }
                let local = match spec {
                    ImportDeclarationSpecifier::ImportSpecifier(s) => &s.local,
                    ImportDeclarationSpecifier::ImportDefaultSpecifier(d) => &d.local,
                    ImportDeclarationSpecifier::ImportNamespaceSpecifier(ns) => &ns.local,
                };
                let kind = if is_image_import {
                    ImportKind::Image
                } else if let Some(ref nv_comp) = native_view_pkg_comp {
                    match spec {
                        ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => {
                            ImportKind::NativeView(self.allocator.alloc_str(nv_comp))
                        }
                        ImportDeclarationSpecifier::ImportSpecifier(s) => {
                            let imported_name = s.imported.name().as_str();
                            if imported_name == nv_comp || imported_name == "default" {
                                ImportKind::NativeView(self.allocator.alloc_str(nv_comp))
                            } else {
                                ImportKind::Unresolved(UnresolvedImport {
                                    imported: imported_name.to_string(),
                                    source: src_path_str.to_string(),
                                    reason: UnresolvedReason::Missing,
                                    available: Vec::new(),
                                })
                            }
                        }
                        ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) => {
                            ImportKind::Opaque
                        }
                    }
                } else {
                    ImportKind::Opaque
                };
                let binding = if is_image_import {
                    Binding::ImageAsset { source: image_source.to_string() }
                } else if is_i18next_import {
                    match spec {
                        ImportDeclarationSpecifier::ImportDefaultSpecifier(_)
                        | ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) => Binding::I18n,
                        ImportDeclarationSpecifier::ImportSpecifier(s) => {
                            match s.imported.name().as_str() {
                                "i18n" => Binding::I18n,
                                "t" => Binding::I18nT(I18nScope::default()),
                                _ => Binding::Import { source: src_path_str.to_string() },
                            }
                        }
                    }
                } else if is_aether_import {
                    match spec {
                        ImportDeclarationSpecifier::ImportSpecifier(s) => {
                            match s.imported.name().as_str() {
                                "i18n" => Binding::I18n,
                                "t" => Binding::I18nT(I18nScope::default()),
                                _ => Binding::Import { source: src_path_str.to_string() },
                            }
                        }
                        _ => Binding::Import { source: src_path_str.to_string() },
                    }
                } else {
                    Binding::Import { source: src_path_str.to_string() }
                };
                self.classify_in(importer, local.symbol_id.get(), binding);
                self.graph.modules[importer.index()]
                    .imports
                    .insert(local.name.as_str(), ImportedName { source: image_source, kind });
            }
        }

        // AE1032: Redundant Ambient Global Import (for proprietary 'aether' /
        // 'aetherux' hook imports; standard native 'react' imports are first-class
        // and portable to stock React apps, so they must compile without AE1032).
        if matches!(
            src_path_str,
            "aether"
                | "aetherux"
                | "@aether/client"
                | "@aetherux/client"
                | "react"
                | "react-i18next"
        ) {
            if let Some(specs) = &import_decl.specifiers {
                for spec in specs {
                    if let ImportDeclarationSpecifier::ImportSpecifier(s) = spec {
                        if s.import_kind.is_type() {
                            continue;
                        }
                        let imported_name = s.imported.name().as_str();
                        // Only names that ambient.d.ts declares belong here.
                        // `camera`, `haptic`, `clipboard`, `share`, `dialog`,
                        // `sys` and `navigate` are deliberately absent: they
                        // are not ambient globals, so telling someone to drop
                        // the import would send them to an undeclared name.
                        // `Aether.camera` is the spelling, and AE1050 is the
                        // diagnostic that says so.
                        if matches!(
                            imported_name,
                            "Aether"
                                | "Trans"
                                | "i18n"
                                | "focus"
                                | "blur"
                                | "select"
                                | "scrollIntoView"
                                | "scrollTo"
                                | "useState"
                                | "useRef"
                                | "useMedia"
                                | "useAudio"
                                | "useVideo"
                                | "useDialog"
                                | "useScrollOffset"
                                | "useScrollProgress"
                                | "useCollapsedFraction"
                                | "useEffect"
                                | "useMemo"
                                | "useCallback"
                                | "useReducer"
                                | "useRouter"
                                | "useNavigate"
                                | "useStorage"
                                | "useSession"
                                | "clearStorage"
                                | "clearSession"
                                | "useId"
                                | "useActionState"
                                | "useTheme"
                                | "useTranslation"
                                | "useQuery"
                                | "useEntity"
                                | "useEntitySet"
                                | "useOptimistic"
                                | "useTool"
                        ) {
                            let span = self.resolve_source_span(
                                s.span.start as usize,
                                (s.span.end.saturating_sub(s.span.start)) as usize,
                            );
                            let file_path_str = self.walk.file_path.to_string_lossy();
                            let msg = format!(
                                "Import '{}' is already provided as an ambient global by ambient.d.ts.",
                                imported_name
                            );
                            self.sink.push(
                                AetherDiagnostic::suggestion_code(
                                    DiagnosticCode::RedundantAmbientImport,
                                    &msg,
                                    &*file_path_str,
                                )
                                .with_span(span)
                                .with_explanation(
                                    "Aether layouts automatically provide reactive hooks, top-level actions, and device APIs without requiring explicit imports.",
                                )
                                .with_suggested_fix("Remove this import to adopt zero-import ergonomics."),
                            );
                        }
                    }
                }
            }
        }

        // AE1039: Suggest useRouter over useNavigate
        if let Some(specs) = &import_decl.specifiers {
            for spec in specs {
                if let ImportDeclarationSpecifier::ImportSpecifier(s) = spec {
                    if !s.import_kind.is_type() && s.imported.name().as_str() == "useNavigate" {
                        let span = self.resolve_source_span(
                            s.span.start as usize,
                            (s.span.end.saturating_sub(s.span.start)) as usize,
                        );
                        let file_path_str = self.walk.file_path.to_string_lossy();
                        self.sink.push(
                            AetherDiagnostic::suggestion_code(
                                DiagnosticCode::PreferUseRouter,
                                "Consider using ambient 'useRouter()' instead of 'useNavigate()'.",
                                &*file_path_str,
                            )
                            .with_span(span)
                            .with_explanation(
                                "Aether provides ambient 'useRouter()' and 'navigate(...)' with deep linking and multiplatform stack integration.",
                            )
                            .with_suggested_fix("Use ambient 'const router = useRouter();' or ambient 'navigate(...)'."),
                        );
                    }
                }
            }
        }

        // AE1053: Suggest Aether Idiomatic Alternatives to React Native / Expo
        if crate::resolver::is_expo_module(src_path_str) || src_path_str == "react-native" {
            if let Some(specs) = &import_decl.specifiers {
                for spec in specs {
                    if let ImportDeclarationSpecifier::ImportSpecifier(s) = spec {
                        if s.import_kind.is_type() {
                            continue;
                        }
                        let imported_name = s.imported.name().as_str();
                        let suggestion = match (src_path_str, imported_name) {
                            (pkg, _) if pkg.contains("haptics") => {
                                Some(("haptic(...)", "ambient 'haptic(...)' from ambient.d.ts"))
                            }
                            (pkg, _) if pkg.contains("clipboard") => {
                                Some(("clipboard.writeText(...)", "ambient 'clipboard' API"))
                            }
                            (pkg, _) if pkg.contains("sharing") => {
                                Some(("share(...)", "ambient 'share(...)' API"))
                            }
                            ("react-native", "useColorScheme") => {
                                Some(("useTheme()", "ambient 'useTheme()' or 'sys.theme'"))
                            }
                            (
                                "react-native",
                                "TouchableOpacity" | "TouchableHighlight" | "Pressable",
                            ) => Some((
                                "<Button> or <Box onTap={...}>",
                                "Aether <Button> or <Box onTap={...}>",
                            )),
                            ("react-native", "StyleSheet") => Some((
                                "inline style objects or tokens",
                                "Aether style objects or theme tokens",
                            )),
                            ("react-native", "View") => Some((
                                "<Box>, <HStack>, or <VStack>",
                                "<Box>, <HStack>, or <VStack>",
                            )),
                            _ => None,
                        };
                        if let Some((target, fix)) = suggestion {
                            let span = self.resolve_source_span(
                                s.span.start as usize,
                                (s.span.end.saturating_sub(s.span.start)) as usize,
                            );
                            let file_path_str = self.walk.file_path.to_string_lossy();
                            self.sink.push(
                                AetherDiagnostic::suggestion_code(
                                    DiagnosticCode::PreferIdiomaticAlternative,
                                    &format!("Consider using Aether '{}' instead of '{}/{}'.", target, src_path_str, imported_name),
                                    &*file_path_str,
                                )
                                .with_span(span)
                                .with_explanation(
                                    "Aether provides optimized ambient APIs and layout primitives that run natively across platforms with zero external library overhead.",
                                )
                                .with_suggested_fix(&format!("Use {} instead.", fix)),
                            );
                        }
                    }
                }
            }
        }

        // An image binds an image asset (above) and is never read.
        if is_image_import {
            return Ok(());
        }
        let module = match self.load_project_module(import_decl.span, src_path_str, importer)? {
            ModuleSource::Script(module) => module,
            ModuleSource::NativeView { component, module } => {
                self.bind_local_native_view_imports(
                    import_decl,
                    src_path_str,
                    &component,
                    importer,
                );
                let module = match module {
                    Some(path) if self.imports_from_package_module(import_decl, &component) => {
                        self.load_local_package_module(import_decl.span, src_path_str, &path)?
                    }
                    _ => None,
                };
                self.bind_package_module_imports(
                    import_decl,
                    src_path_str,
                    &component,
                    module,
                    importer,
                );
                return Ok(());
            }
            ModuleSource::Shell if native_view_pkg_comp.is_some() => {
                let component = native_view_pkg_comp.unwrap_or_default();
                let module = if self.imports_from_package_module(import_decl, &component) {
                    self.load_package_module(import_decl.span, src_path_str)?
                } else {
                    None
                };
                self.bind_package_module_imports(
                    import_decl,
                    src_path_str,
                    &component,
                    module,
                    importer,
                );
                return Ok(());
            }
            ModuleSource::Json(path) => {
                self.import_json(import_decl, src_path_str, &path);
                return Ok(());
            }
            ModuleSource::FailedProject => {
                self.bind_failed_module_imports(import_decl, src_path_str, importer);
                return Ok(());
            }
            // Provided by the shell, already reported, or a file that binds
            // nothing (a stylesheet): nothing more to bind.
            ModuleSource::Shell
            | ModuleSource::Unresolved
            | ModuleSource::Image(_)
            | ModuleSource::Other(_) => return Ok(()),
        };
        self.bind_module_imports(import_decl, src_path_str, module, importer, None);
        self.alias_imported_stylesheets(import_decl, module, importer);
        Ok(())
    }

    /// Gives the style blocks `import_decl` takes from `module` their local
    /// names in `importer`.
    fn alias_imported_stylesheets(
        &mut self,
        import_decl: &'a ImportDeclaration<'a>,
        module: ModuleId,
        importer: ModuleId,
    ) {
        if let Some(specs) = &import_decl.specifiers {
            let source = module;
            for spec in specs {
                match spec {
                    ImportDeclarationSpecifier::ImportSpecifier(s) => {
                        if s.import_kind.is_type() {
                            continue;
                        }
                        let imported_name = s.imported.name().as_str();
                        let local_name = s.local.name.as_str();
                        if self.styles.names.contains(&(source, imported_name)) {
                            self.styles.names.insert((importer, local_name));
                            self.alias_stylesheet(source, imported_name, importer, local_name);
                        } else if let Some(&ns_mod) = self.graph.modules[source.index()]
                            .exported_namespaces
                            .get(imported_name)
                        {
                            self.styles.names.insert((importer, local_name));
                            self.alias_all_stylesheets(ns_mod, importer, local_name);
                        }
                    }
                    ImportDeclarationSpecifier::ImportDefaultSpecifier(def) => {
                        let local_name = def.local.name.as_str();
                        if self.styles.names.contains(&(source, "default")) {
                            self.styles.names.insert((importer, local_name));
                            self.alias_stylesheet(source, "default", importer, local_name);
                        } else if let Some(&ns_mod) =
                            self.graph.modules[source.index()].exported_namespaces.get("default")
                        {
                            self.styles.names.insert((importer, local_name));
                            self.alias_all_stylesheets(ns_mod, importer, local_name);
                        }
                    }
                    ImportDeclarationSpecifier::ImportNamespaceSpecifier(ns) => {
                        let local_name = ns.local.name.as_str();
                        self.styles.names.insert((importer, local_name));
                        self.alias_all_stylesheets(source, importer, local_name);
                    }
                }
            }
        }
    }

    /// The source an image at `path` (lexically normalized, inside the
    /// source root) is emitted as: `/` and its path from the source root,
    /// the layout the build copies images in (`dist/<path from src>`).
    /// Every client resolves that the same way: the browser from the site
    /// root, Android and iOS against their server base URL (which may carry
    /// a path prefix), the native renderer from its assets directory. A
    /// path relative to the importing file means something different on
    /// each, and is right on none for a file below the top of `src`. `None`
    /// for an in-memory compile, which has no source root.
    pub(super) fn image_source_url(&self, path: &Path) -> Option<String> {
        if self.graph.import_root.as_os_str().is_empty() {
            return None;
        }
        let rel = path.strip_prefix(&self.graph.import_root).ok()?;
        let parts: Vec<String> =
            rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        (!parts.is_empty()).then(|| format!("/{}", parts.join("/")))
    }

    /// The source the image import `src` of `importer` binds: resolved as
    /// a script import is (relative, `@/`, `~/`, `/`, tsconfig `paths`) and
    /// emitted by [`Self::image_source_url`]. One outside the source root is
    /// AE1061 and binds as written; so does one that is not a project path
    /// at all, or any import of an in-memory compile.
    fn image_import_source(&mut self, span: Span, src: &'a str, importer: ModuleId) -> &'a str {
        if self.graph.import_root.as_os_str().is_empty() {
            return src;
        }
        match self.resolve_project_module_request(importer, src) {
            ProjectModuleResolution::InRoot(path) => {
                match self.image_source_url(&normalize_lexically(&path)) {
                    Some(url) => self.allocator.alloc_str(&url),
                    None => src,
                }
            }
            ProjectModuleResolution::OutsideRoot(resolved) => {
                self.report_outside_root(span, src, &resolved);
                src
            }
            ProjectModuleResolution::NotProjectModule => src,
        }
    }

    fn bind_local_native_view_imports(
        &mut self,
        import_decl: &'a ImportDeclaration<'a>,
        source: &'a str,
        component: &str,
        importer: ModuleId,
    ) {
        let Some(specs) = &import_decl.specifiers else {
            return;
        };
        let comp_alloc: &'a str = self.allocator.alloc_str(component);
        for spec in specs {
            match spec {
                ImportDeclarationSpecifier::ImportDefaultSpecifier(def) => {
                    self.graph.modules[importer.index()].imports.insert(
                        def.local.name.as_str(),
                        ImportedName { source, kind: ImportKind::NativeView(comp_alloc) },
                    );
                }
                ImportDeclarationSpecifier::ImportSpecifier(named) => {
                    if named.import_kind.is_type() {
                        continue;
                    }
                    let imported_name = named.imported.name().as_str();
                    let kind = if imported_name == component || imported_name == "default" {
                        ImportKind::NativeView(comp_alloc)
                    } else {
                        ImportKind::Unresolved(UnresolvedImport {
                            imported: imported_name.to_string(),
                            source: source.to_string(),
                            reason: UnresolvedReason::Missing,
                            available: Vec::new(),
                        })
                    };
                    self.graph.modules[importer.index()]
                        .imports
                        .insert(named.local.name.as_str(), ImportedName { source, kind });
                }
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) => {}
            }
        }
    }

    /// Whether `import_decl` takes anything from the package's `module`: a name
    /// that is neither the component nor only a type, or the whole namespace.
    /// A package's module is read only then, so importing just the component
    /// costs what it always did.
    fn imports_from_package_module(
        &self,
        import_decl: &'a ImportDeclaration<'a>,
        component: &str,
    ) -> bool {
        import_decl.specifiers.iter().flatten().any(|spec| match spec {
            ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => false,
            ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) => true,
            ImportDeclarationSpecifier::ImportSpecifier(s) => {
                !s.import_kind.is_type()
                    && !is_package_component(s.imported.name().as_str(), component)
            }
        })
    }

    /// The module of the native view package `package` (README.md §8.5), parsed
    /// into the graph; `None` when it has none or can't be read (AE1062).
    fn load_package_module(
        &mut self,
        span: Span,
        package: &str,
    ) -> Result<Option<ModuleId>, CompileError> {
        let root = self.graph.import_root.clone();
        let found =
            aether_web_ssr::native_views::native_view_package_module(package, &app_dirs_of(&root));
        match found {
            None => Ok(None),
            Some(Ok(module)) => self.load_module_text(&module.path, module.source).map(Some),
            Some(Err(error)) => {
                self.report_package_module_unreadable(span, package, &error);
                Ok(None)
            }
        }
    }

    /// [`Self::load_package_module`] for a package folder imported by path.
    fn load_local_package_module(
        &mut self,
        span: Span,
        source: &str,
        path: &Path,
    ) -> Result<Option<ModuleId>, CompileError> {
        match self.graph.resolver.read_to_string(path) {
            Ok(text) => self.load_module_text(path, text).map(Some),
            Err(error) => {
                let error = format!("{}: {error}", path.display());
                self.report_package_module_unreadable(span, source, &error);
                Ok(None)
            }
        }
    }

    fn load_module_text(&mut self, path: &Path, text: String) -> Result<ModuleId, CompileError> {
        let path = normalize_lexically(path);
        if let Some(&module) = self.graph.by_path.get(&path) {
            return Ok(module);
        }
        let source_type = SourceType::from_path(&path).unwrap_or(SourceType::tsx());
        let module = self.parse_module(&path, text, source_type)?;
        self.process_module_imports(module)?;
        Ok(module)
    }

    fn report_package_module_unreadable(&mut self, raw_span: Span, package: &str, error: &str) {
        let span = self.resolve_source_span(
            raw_span.start as usize,
            raw_span.end.saturating_sub(raw_span.start) as usize,
        );
        self.sink.push(
            AetherDiagnostic::error_code(
                DiagnosticCode::ModuleNotFound,
                format!("The module of native view package '{package}' could not be read ({error})."),
                self.walk.file_path.to_string_lossy().to_string(),
            )
            .with_span(span)
            .with_explanation(
                "The package's manifest names a `module` whose exports can be imported from the package name.",
            )
            .with_suggested_fix("Reinstall the package, or run `bin/aether build` to update aether.lock.json."),
        );
    }

    /// Every name importable from a package: its component and the value
    /// exports of its `module`.
    fn package_export_names(&self, component: &str, module: Option<ModuleId>) -> Vec<String> {
        let mut names: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
        names.insert(component);
        if let Some(module) = module {
            let module = &self.graph.modules[module.index()];
            names.extend(module.exported_callables.keys());
            names.extend(module.export_targets.keys());
            names.extend(module.exported_namespaces.keys());
            names.extend(module.functions.exported_values.iter());
            names.remove("default");
        }
        names.into_iter().map(str::to_owned).collect()
    }

    /// Binds what `import_decl` names of a package's `module`, as an import of
    /// a local file would bind it, and reports the names the package doesn't
    /// export (AE1047; one written as a tag is reported there). The component
    /// stays the native view whatever the module exports.
    fn bind_package_module_imports(
        &mut self,
        import_decl: &'a ImportDeclaration<'a>,
        source: &'a str,
        component: &str,
        module: Option<ModuleId>,
        importer: ModuleId,
    ) {
        if let Some(module) = module {
            self.bind_module_imports(import_decl, source, module, importer, Some(component));
            self.alias_imported_stylesheets(import_decl, module, importer);
        }
        let available = self.package_export_names(component, module);
        for spec in import_decl.specifiers.iter().flatten() {
            let ImportDeclarationSpecifier::ImportSpecifier(named) = spec else {
                continue;
            };
            let imported = named.imported.name().as_str();
            if named.import_kind.is_type()
                || is_package_component(imported, component)
                || available.iter().any(|name| name == imported)
            {
                continue;
            }
            let info = &mut self.graph.modules[importer.index()];
            let local = named.local.name.as_str();
            if let Some(ImportedName { kind: ImportKind::Unresolved(unresolved), .. }) =
                info.imports.get_mut(local)
            {
                unresolved.available = available.clone();
            }
            // TypeScript drops an import that is only used as a type, and the
            // package's types are not in its module.
            let used_as_value = named.local.symbol_id.get().is_some_and(|symbol| {
                info.scoping.get_resolved_references(symbol).any(|r| r.is_value())
            });
            if !used_as_value || info.tags.contains(local) {
                continue;
            }
            let span = self.resolve_source_span(
                named.span.start as usize,
                named.span.end.saturating_sub(named.span.start) as usize,
            );
            self.sink.push(
                AetherDiagnostic::error_code(
                    DiagnosticCode::UnresolvedImportedComponent,
                    format!(
                        "'{source}' has no export named `{imported}`; it exports {}.",
                        quoted_names(&available)
                    ),
                    self.walk.file_path.to_string_lossy().to_string(),
                )
                .with_title("Unresolved Import")
                .with_span(span)
                .with_explanation(
                    "A native view package exports its component and what its manifest's `module` file exports.",
                )
                .with_suggested_fix(format!("Import one of the names '{source}' exports.")),
            );
        }
    }

    /// Records a re-export from a native view package: the component as an
    /// asset export, the rest from the package's `module`.
    fn reexport_package(
        &mut self,
        span: Span,
        src: &'a str,
        component: &str,
        module: Option<ModuleId>,
        importer: ModuleId,
        names: ReexportNames<'a>,
    ) {
        if let Some(module) = module {
            let info = &mut self.graph.modules[importer.index()];
            info.reexport_modules.insert(src, module);
            if !info.imported_modules.contains(&module) {
                info.imported_modules.push(module);
            }
        }
        match names {
            ReexportNames::Named(specifiers) => {
                let available = self.package_export_names(component, module);
                for specifier in specifiers.iter().filter(|s| !s.export_kind.is_type()) {
                    let local = specifier.local.name().as_str();
                    if is_package_component(local, component) {
                        let exported = specifier.exported.name().as_str();
                        self.graph.modules[importer.index()]
                            .asset_reexports
                            .insert(exported, AssetExport::NativeView(component.to_owned()));
                    } else if !available.iter().any(|name| name == local) {
                        self.report_unsupported_asset_reexport(
                            specifier.span,
                            format!(
                                "'{src}' exports native view '{component}', so it has no export named '{local}'; it exports {}.",
                                quoted_names(&available)
                            ),
                        );
                    }
                }
            }
            ReexportNames::Star => {
                let comp_str: &'a str = self.allocator.alloc_str(component);
                self.graph.modules[importer.index()]
                    .asset_reexports
                    .insert(comp_str, AssetExport::NativeView(component.to_owned()));
            }
            ReexportNames::StarAs if module.is_some() => {}
            ReexportNames::StarAs => self.report_unsupported_asset_reexport(
                span,
                format!("`export * as` from native view '{src}' is not supported."),
            ),
        }
    }

    fn bind_failed_module_imports(
        &mut self,
        import_decl: &'a ImportDeclaration<'a>,
        source: &'a str,
        importer: ModuleId,
    ) {
        let Some(specs) = &import_decl.specifiers else {
            return;
        };
        for spec in specs {
            let local = match spec {
                ImportDeclarationSpecifier::ImportDefaultSpecifier(def) => def.local.name.as_str(),
                ImportDeclarationSpecifier::ImportSpecifier(named) => {
                    if named.import_kind.is_type() {
                        continue;
                    }
                    named.local.name.as_str()
                }
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) => continue,
            };
            self.graph.modules[importer.index()]
                .imports
                .insert(local, ImportedName { source, kind: ImportKind::FailedModule });
        }
    }

    /// The component a local package folder's manifest declares, and the path of
    /// its `module` inside the folder.
    fn probe_local_native_view_manifest(
        &self,
        requested: &Path,
    ) -> Option<(String, Option<PathBuf>)> {
        if requested.extension().is_some() {
            return None;
        }
        let manifest_path = normalize_lexically(&requested.join("aether_native_view.json"));
        if !is_within(&manifest_path, &self.graph.import_root) {
            return None;
        }
        let text = self.graph.resolver.read_to_string(&manifest_path).ok()?;
        let parsed = serde_json::from_str::<serde_json::Value>(&text).ok();
        let component = parsed
            .as_ref()
            .and_then(|v| v.get("component"))
            .and_then(|c| c.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                requested
                    .file_name()
                    .and_then(|n| n.to_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            })?;
        let module = parsed.as_ref().and_then(|v| crate::resolver::local_module_path(requested, v));
        if let Some(manifest) = parsed {
            if manifest.get("name").is_some() {
                aether_web_ssr::native_views::register_native_view_schema(&component, &manifest);
            }
        }
        Some((component, module))
    }

    fn probe_implicit_local_native_view(&self, requested: &Path) -> Option<String> {
        if requested.extension().is_some() {
            return None;
        }
        let view = requested.file_name().and_then(|n| n.to_str()).filter(|s| !s.is_empty())?;
        let exists =
            crate::resolver::confined_native_view_candidates(requested, &self.graph.import_root)
                .into_iter()
                .any(|cand| self.graph.resolver.read_to_string(&cand).is_ok());
        exists.then(|| view.to_owned())
    }

    /// What the project module specifier `src` of `importer` names, loaded:
    /// the one place an import and a re-export resolve it, confine it to
    /// the source root, probe its candidates, and parse and recurse into the
    /// module -- reporting AE1004 (a bare package), AE1061 (outside the
    /// root) and AE1062 (not found) at `span`. A `.json` file or an image is
    /// resolved but not read: what it binds is the caller's to decide.
    pub(super) fn load_project_module(
        &mut self,
        span: Span,
        src: &'a str,
        importer: ModuleId,
    ) -> Result<ModuleSource, CompileError> {
        if crate::resolver::is_builtin_allowed_module(src) {
            return Ok(ModuleSource::Shell);
        }
        let requested = match self.resolve_project_module_request(importer, src) {
            ProjectModuleResolution::OutsideRoot(resolved) => {
                self.report_outside_root(span, src, &resolved);
                return Ok(ModuleSource::FailedProject);
            }
            ProjectModuleResolution::NotProjectModule => {
                self.report_forbidden_module_import(span, src);
                return Ok(ModuleSource::Unresolved);
            }
            ProjectModuleResolution::InRoot(path) => path,
        };
        if src.ends_with(".json") {
            return Ok(ModuleSource::Json(requested));
        }
        if is_image_specifier(src) {
            return Ok(ModuleSource::Image(normalize_lexically(&requested)));
        }
        if let Some((component, module)) = self.probe_local_native_view_manifest(&requested) {
            return Ok(ModuleSource::NativeView { component, module });
        }
        let candidate = if requested.extension().is_none() {
            find_first_confined_candidate(&requested, &self.graph.import_root, |c| {
                self.graph.by_path.contains_key(c) || self.graph.resolver.read_to_string(c).is_ok()
            })
        } else {
            Some(normalize_lexically(&requested)).filter(|p| is_within(p, &self.graph.import_root))
        };
        let Some(candidate) = candidate else {
            self.report_outside_root(span, src, &requested);
            return Ok(ModuleSource::FailedProject);
        };
        if let Some(&module) = self.graph.by_path.get(&candidate) {
            return Ok(ModuleSource::Script(module));
        }
        if candidate.extension().and_then(|e| e.to_str()) == Some("html") {
            return match self.graph.resolver.read_to_string(&candidate) {
                Ok(_) => {
                    if let Some(stem) =
                        candidate.file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty())
                    {
                        Ok(ModuleSource::NativeView { component: stem.to_owned(), module: None })
                    } else {
                        Ok(ModuleSource::Other(candidate))
                    }
                }
                Err(error) => {
                    let candidates = confined_candidates(&requested, &self.graph.import_root);
                    self.report_module_not_found(span, src, &requested, &candidates, &error);
                    Ok(ModuleSource::FailedProject)
                }
            };
        }
        let Ok(source_type) = SourceType::from_path(&candidate) else {
            return Ok(ModuleSource::Other(candidate));
        };
        match self.graph.resolver.read_to_string(&candidate) {
            Ok(sub_src) => {
                let module = self.parse_module(&candidate, sub_src, source_type)?;
                self.process_module_imports(module)?;
                Ok(ModuleSource::Script(module))
            }
            Err(error) => {
                if let Some(component) = self.probe_implicit_local_native_view(&requested) {
                    return Ok(ModuleSource::NativeView { component, module: None });
                }
                let candidates = confined_candidates(&requested, &self.graph.import_root);
                self.report_module_not_found(span, src, &requested, &candidates, &error);
                Ok(ModuleSource::FailedProject)
            }
        }
    }

    /// Loads the source of a re-export of `importer` (`export ... from`,
    /// `export * from`, `export * as ns from`; `names` says which) through
    /// [`Self::load_project_module`]. A script module is recorded for the
    /// export tables (`finalize_module_exports`). An asset re-exports only
    /// its default -- `export { default as Logo } from './logo.png'` -- which
    /// is recorded as an asset export; any other form of re-export of an
    /// asset, or of a file that is neither a script nor an asset, exports
    /// nothing and is reported (AE1087).
    pub(super) fn load_reexport_module(
        &mut self,
        span: Span,
        src: &'a str,
        importer: ModuleId,
        names: ReexportNames<'a>,
    ) -> Result<(), CompileError> {
        let asset = match self.load_project_module(span, src, importer)? {
            ModuleSource::Script(module) => {
                let importer_mod = &mut self.graph.modules[importer.index()];
                importer_mod.reexport_modules.insert(src, module);
                if !importer_mod.imported_modules.contains(&module) {
                    importer_mod.imported_modules.push(module);
                }
                return Ok(());
            }
            ModuleSource::NativeView { component, module } => {
                let module = match module {
                    Some(path) => self.load_local_package_module(span, src, &path)?,
                    None => None,
                };
                self.reexport_package(span, src, &component, module, importer, names);
                return Ok(());
            }
            ModuleSource::Shell => {
                let component =
                    aether_web_ssr::native_views::native_view_component_for_package(src);
                if let Some(component) = component {
                    let module = self.load_package_module(span, src)?;
                    self.reexport_package(span, src, &component, module, importer, names);
                }
                return Ok(());
            }
            ModuleSource::FailedProject | ModuleSource::Unresolved => return Ok(()),
            ModuleSource::Json(path) => AssetExport::Json(path),
            ModuleSource::Image(path) => {
                AssetExport::Image(self.image_source_url(&path).unwrap_or_else(|| src.to_owned()))
            }
            ModuleSource::Other(_) => {
                self.report_unsupported_asset_reexport(
                    span,
                    format!("'{src}' is neither a script module nor an image or JSON asset, so it has nothing to re-export."),
                );
                return Ok(());
            }
        };
        match names {
            ReexportNames::Named(specifiers) => {
                for specifier in specifiers.iter().filter(|s| !s.export_kind.is_type()) {
                    let local = specifier.local.name().as_str();
                    if local == "default" {
                        let exported = specifier.exported.name().as_str();
                        self.graph.modules[importer.index()]
                            .asset_reexports
                            .insert(exported, asset.clone());
                    } else {
                        self.report_unsupported_asset_reexport(
                            specifier.span,
                            format!("'{src}' is an asset, which exports only its default; it has no export named '{local}'."),
                        );
                    }
                }
            }
            ReexportNames::Star => self.report_unsupported_asset_reexport(
                span,
                format!("`export *` from the asset '{src}' re-exports nothing: an asset has only a default export."),
            ),
            ReexportNames::StarAs => self.report_unsupported_asset_reexport(
                span,
                format!("`export * as` from the asset '{src}' is not supported: an asset has only a default export."),
            ),
        }
        Ok(())
    }

    /// AE1087: a re-export an asset (or a non-script file) cannot satisfy.
    fn report_unsupported_asset_reexport(&mut self, raw_span: Span, message: String) {
        let span = self.resolve_source_span(
            raw_span.start as usize,
            raw_span.end.saturating_sub(raw_span.start) as usize,
        );
        self.sink.push(
            AetherDiagnostic::warning_code(
                DiagnosticCode::UnsupportedAssetReexport,
                message,
                self.walk.file_path.to_string_lossy().to_string(),
            )
            .with_span(span)
            .with_explanation(
                "An image or JSON file is a module with a single default export: an image binds an image asset and a JSON file seeds state, exactly as a direct import does. Nothing else can be re-exported from it.",
            )
            .with_suggested_fix("Re-export the default under a name: `export { default as Name } from './file'`."),
        );
    }

    /// The module a re-export statement of `importer` names. Every source
    /// `load_reexport_module` resolved is recorded in
    /// `reexport_modules`; one it did not resolve (not found, outside the
    /// root, not a script) is not in the graph either, so there is nothing
    /// else to look up.
    fn reexported_module(&self, importer: ModuleId, src_path_str: &str) -> Option<ModuleId> {
        self.graph.modules[importer.index()].reexport_modules.get(src_path_str).copied()
    }

    /// [`Self::import_root`] as a diagnostic names it. An in-memory source
    /// has no directory, so its root is the empty path.
    pub(super) fn describe_import_root(&self) -> String {
        if self.graph.import_root.as_os_str().is_empty() {
            "the importing file's own directory".to_owned()
        } else {
            format!("'{}'", self.graph.import_root.display())
        }
    }

    /// AE1061: `source` names a file outside [`Self::import_root`]. Nothing
    /// is read on its behalf and the names it imports stay unbound, exactly
    /// as for a module that does not exist.
    fn report_outside_root(&mut self, raw_span: Span, source: &str, resolved: &Path) {
        let span = self.resolve_source_span(
            raw_span.start as usize,
            raw_span.end.saturating_sub(raw_span.start) as usize,
        );
        let message = format!(
            "Import '{}' resolves to '{}', outside the source root {}.",
            source,
            resolved.display(),
            self.describe_import_root()
        );
        self.sink.push(
            AetherDiagnostic::error_code(
                DiagnosticCode::ImportOutsideSourceRoot,
                message,
                self.walk.file_path.to_string_lossy().to_string(),
            )
            .with_span(span)
            .with_explanation(
                "Relative imports must resolve within the compiler's source root (the app's `src` directory, or the importing file's directory when no source root is configured). Files outside the source root are never read.",
            )
            .with_suggested_fix("Move the file inside the source root and import it from there."),
        );
    }

    /// AE1062: the module `source` names could not be read (`requested` is
    /// the path it resolved to before extension probing, `candidates` the
    /// files actually probed for it -- only those inside the root, so the
    /// message never suggests a file the compiler would refuse to read).
    /// Fails compilation under Parity and Strict; Permissive recovers tags
    /// using its names as host-rendered custom components (`custom_type`).
    fn report_module_not_found(
        &mut self,
        raw_span: Span,
        source: &str,
        requested: &Path,
        candidates: &[PathBuf],
        error: &std::io::Error,
    ) {
        let span = self.resolve_source_span(
            raw_span.start as usize,
            raw_span.end.saturating_sub(raw_span.start) as usize,
        );
        let message = if requested.extension().is_none() {
            let dir = requested.parent().unwrap_or_else(|| Path::new(""));
            let names: Vec<String> = candidates
                .iter()
                .map(|c| c.strip_prefix(dir).unwrap_or(c).display().to_string())
                .collect();
            let list = match names.split_last() {
                Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
                Some((last, _)) => last.clone(),
                None => "index.tsx".to_owned(),
            };
            let dir = dir.display().to_string();
            let dir = if dir.is_empty() {
                "the importing file's own directory".to_owned()
            } else {
                format!("'{dir}'")
            };
            format!("Module '{source}' was not found: no {list} in {dir}.")
        } else {
            format!("Module '{}' could not be read ('{}': {}).", source, requested.display(), error)
        };
        self.sink.push(
            AetherDiagnostic::error_code(
                DiagnosticCode::ModuleNotFound,
                message,
                self.walk.file_path.to_string_lossy().to_string(),
            )
            .with_span(span)
            .with_explanation(
                "Imported project modules and local native view folders must exist on disk within the source root (in Permissive Mode, unresolved tags recover as host-rendered `custom_type` components).",
            )
            .with_suggested_fix(
                "Fix the import path or create the module on disk (or import packaged native views from their package name, `@scope/name`).",
            ),
        );
    }

    /// The default import of a `.json` file seeds the state key named by its
    /// binding with the file's value. AE1063 when the file cannot be read or
    /// is not JSON, so an unseeded key is never silent.
    pub(super) fn import_json(
        &mut self,
        import_decl: &ImportDeclaration<'a>,
        source: &str,
        path: &Path,
    ) {
        let default = import_decl.specifiers.iter().flatten().find_map(|spec| match spec {
            ImportDeclarationSpecifier::ImportDefaultSpecifier(def) => {
                Some((def.local.name.as_str(), def.local.symbol_id.get()))
            }
            _ => None,
        });
        self.seed_json_state(default, source, path, import_decl.span);
    }

    /// Reads the JSON file at `path` (imported as `source`) and, given the
    /// binding its default is bound to -- a direct import's, or an
    /// importer's of a re-exported JSON default -- seeds the state key of
    /// that name with it. AE1063 at `raw_span` when the file cannot be read
    /// or is not JSON.
    pub(super) fn seed_json_state(
        &mut self,
        binding: Option<(&'a str, Option<SymbolId>)>,
        source: &str,
        path: &Path,
        raw_span: Span,
    ) {
        let failure = match self.graph.resolver.read_to_string(path) {
            Ok(text) => match serde_json::from_str::<serde_json::Value>(&text) {
                Ok(value) => {
                    if let Some((name, symbol)) = binding {
                        self.state.initial.insert(name.to_string(), value);
                        self.classify(symbol, Binding::StateValue { key: name.to_string() });
                    }
                    return;
                }
                Err(error) => format!("JSON import '{source}' is not valid JSON: {error}."),
            },
            Err(error) => format!(
                "JSON import '{}' could not be read ('{}': {}).",
                source,
                path.display(),
                error
            ),
        };
        let span = self.resolve_source_span(
            raw_span.start as usize,
            raw_span.end.saturating_sub(raw_span.start) as usize,
        );
        self.sink.push(
            AetherDiagnostic::error_code(
                DiagnosticCode::InvalidJsonImport,
                failure,
                self.walk.file_path.to_string_lossy().to_string(),
            )
            .with_span(span)
            .with_explanation(
                "Default JSON imports seed initial state with the parsed JSON content. Because this file could not be loaded, its state key remains unset.",
            )
            .with_suggested_fix("Fix the JSON syntax or import path so the file can be read from the source root."),
        );
    }

    /// Parses the module a relative import resolved to, records its
    /// stylesheets, and adds it to the graph. A syntax error or a nesting
    /// violation in the module is a build error, exactly as in the route
    /// file; skipping the module silently would turn every tag it should
    /// have provided into an unknown component.
    pub(super) fn parse_module(
        &mut self,
        path: &Path,
        source: String,
        source_type: SourceType,
    ) -> Result<ModuleId, CompileError> {
        let (source, program, id) = if let Some(cached) =
            get_or_parse_cached_module(&source, source_type)
        {
            let source: &'a str = cached.source;
            let program: &'a Program<'a> = unsafe {
                std::mem::transmute::<&'static Program<'static>, &'a Program<'a>>(cached.program)
            };
            let functions: ModuleFunctions<'a> = unsafe {
                std::mem::transmute::<ModuleFunctions<'static>, ModuleFunctions<'a>>(
                    cached.functions.clone(),
                )
            };
            let symbols = ModuleSymbols::new(&cached.scoping);
            let id = ModuleId(self.graph.modules.len() as u32);
            let root_body = BodyId::new(self.scope.bodies.len());
            self.scope.bodies.push(Body {
                module: id,
                scope: cached.scoping.root_scope_id(),
                parent: View::default(),
                params: None,
                lexical_parent: None,
                active_frame: None,
            });
            self.graph.by_path.insert(normalize_lexically(path), id);
            self.graph.modules.push(Module {
                path: path.to_path_buf(),
                source,
                program,
                line_index: LineIndex::new(source),
                scoping: ModuleScoping::Borrowed(&cached.scoping),
                symbols,
                functions,
                tags: cached.tags.clone(),
                root_body,
                imports: HashMap::new(),
                module_names: HashMap::new(),
                import_targets: HashMap::new(),
                exported_callables: HashMap::new(),
                export_targets: HashMap::new(),
                exported_namespaces: HashMap::new(),
                reexport_modules: HashMap::new(),
                asset_reexports: HashMap::new(),
                asset_exports: HashMap::new(),
                imported_modules: Vec::new(),
            });
            (source, program, id)
        } else {
            let path_str = path.to_string_lossy().to_string();
            let path_str = path_str.as_str();
            let source: &'a str = self.allocator.alloc_str(&source);
            if let Err(violation) = prescan::check_source(source) {
                self.sink.push(source_limit_diagnostic(&violation, source, path_str));
                return Err(CompileError::Aborted);
            }
            let parsed = Parser::new(self.allocator, source, source_type).parse();
            if !parsed.diagnostics.is_empty() {
                let line_index = LineIndex::new(source);
                for err in &parsed.diagnostics {
                    self.sink.push(parse_error_diagnostic(err, &line_index, path_str));
                }
                return Err(CompileError::Aborted);
            }
            // Same gate as the route file: nothing may walk a tree that nests
            // past the limits, and every function in this file is about to
            // become inlinable.
            if let Err(violation) = limits::check_program(&parsed.program) {
                self.sink.push(nesting_limit_diagnostic(&violation, source, path_str));
                return Err(CompileError::Aborted);
            }
            let program: &'a Program<'a> = self.allocator.alloc(parsed.program);
            let id = self.register_module(path.to_path_buf(), source, program);
            (source, program, id)
        };
        let _ = source;
        // The module's stylesheets are read as the module: a finding in a
        // style object carries this file's path and positions, and the
        // binding is classified in this file's scope. Its plain constants
        // are classified after them, in the same scope, so a component of
        // the module reads `const PADDING = 16` as the route reads its own.
        let previous = self.enter_module(id);
        for statement in &program.body {
            match statement {
                Statement::ExportDefaultDeclaration(export) => {
                    if let ExportDefaultDeclarationKind::ClassDeclaration(class) =
                        &export.declaration
                    {
                        if !class.declare {
                            let sym = class
                                .id
                                .as_ref()
                                .and_then(|id| id.symbol_id.get())
                                .or_else(|| Some(self.module().symbols.default_symbol()));
                            self.classify(sym, Binding::ModuleValue { init: None });
                        }
                    } else if let Some(expr) = export.declaration.as_expression() {
                        match expr.without_parentheses() {
                            Expression::Identifier(ident) => {
                                let module = self.walk.module;
                                if self.styles.names.contains(&(module, ident.name.as_str())) {
                                    self.styles.names.insert((module, "default"));
                                    self.alias_stylesheet(
                                        module,
                                        ident.name.as_str(),
                                        module,
                                        "default",
                                    );
                                }
                            }
                            _ => {
                                self.extract_stylesheet_from_expression("default", expr);
                                if !self.styles.names.contains(&(self.walk.module, "default"))
                                    && !components::is_function_valued(Some(expr))
                                {
                                    let default_sym = self.module().symbols.default_symbol();
                                    self.classify(
                                        Some(default_sym),
                                        Binding::ModuleValue { init: Some(expr) },
                                    );
                                }
                            }
                        }
                    }
                }
                Statement::ExportDeclaration(export) => match &export.declaration {
                    Declaration::VariableDeclaration(var_decl) => {
                        self.extract_stylesheet_declarations(var_decl);
                        self.classify_imported_module_values(var_decl);
                    }
                    Declaration::ClassDeclaration(class) if !class.declare => {
                        if let Some(id) = &class.id {
                            self.classify(id.symbol_id.get(), Binding::ModuleValue { init: None });
                        }
                    }
                    _ => {}
                },
                Statement::VariableDeclaration(var_decl) => {
                    self.extract_stylesheet_declarations(var_decl);
                    self.classify_imported_module_values(var_decl);
                }
                Statement::ClassDeclaration(class) if !class.declare => {
                    if let Some(id) = &class.id {
                        self.classify(id.symbol_id.get(), Binding::ModuleValue { init: None });
                    }
                }
                _ => {}
            }
        }
        // Its top-level functions are sorted as the route's are (1.14): a
        // component if a tag of this file names it or its body has JSX, else
        // a helper. `resolve_component` inlines whichever function a tag in
        // the module names, whatever the table says; the table is what the
        // module's own expressions read. A helper of the module is hoisted
        // into the route's script when something the route runs reads it
        // (`components::demand_declaration`).
        let mut functions: Vec<&'a Function<'a>> =
            self.graph.modules[id.index()].functions.declared.values().copied().collect();
        if let Some(default_func) = self.graph.modules[id.index()].functions.default {
            if !functions.iter().any(|f| std::ptr::eq(*f, default_func)) {
                functions.push(default_func);
            }
        }
        for func in functions {
            let binding = if self.is_component_declaration(func) {
                Binding::Component { func, module: id }
            } else {
                Binding::Helper
            };
            self.classify(declared_symbol(func), binding);
        }
        self.enter_module(previous);
        self.finalize_module_exports(id);
        Ok(id)
    }

    /// Populates `id`'s resolved export tables (`exported_callables`,
    /// `export_targets`, `exported_namespaces`) from its own declarations
    /// and any re-export statements (`export { a as b } from './other'`,
    /// `export * from './other'`, `export * as ns from './other'`). Called
    /// in post-order after `id`'s imports and re-export sources have been
    /// processed.
    pub(super) fn finalize_module_exports(&mut self, id: ModuleId) {
        let mut callables: HashMap<&'a str, (&'a Function<'a>, ModuleId)> = HashMap::new();
        let mut targets: HashMap<&'a str, (ModuleId, SymbolId)> = HashMap::new();
        let mut namespaces: HashMap<&'a str, ModuleId> = HashMap::new();
        let mut style_aliases: Vec<(ModuleId, &'a str, &'a str)> = Vec::new();
        let mut star_sources: Vec<ModuleId> = Vec::new();
        let mut assets: HashMap<&'a str, AssetExport> = HashMap::new();

        {
            let module = &self.graph.modules[id.index()];
            assets.extend(module.asset_reexports.iter().map(|(&k, v)| (k, v.clone())));
            for (&name, &func) in &module.functions.exported {
                callables.insert(name, (func, id));
                if let Some(sym) = declared_symbol(func) {
                    targets.insert(name, (id, sym));
                }
            }
            if let Some(func) = module.functions.default {
                callables.insert("default", (func, id));
                if let Some(sym) = declared_symbol(func) {
                    targets.insert("default", (id, sym));
                }
            }
            for &name in &module.functions.exported_values {
                let local = self.local_name_of_export(id, name);
                if local != name && self.styles.names.contains(&(id, local)) {
                    style_aliases.push((id, local, name));
                }
                if let Some(ImportedName {
                    kind: ImportKind::Component { func, module: def_mod },
                    ..
                }) = module.imports.get(local)
                {
                    callables.insert(name, (*func, *def_mod));
                }
                if let Some(asset) = self.local_asset(id, local) {
                    assets.insert(name, asset);
                }
                if let Some(sym) = self.exported_value_symbol(id, name) {
                    let target = module.import_targets.get(&sym).copied().unwrap_or((id, sym));
                    targets.insert(name, target);
                    if let Some(Binding::ModuleNamespace { module: ns_mod, .. }) =
                        module.symbols.get(sym)
                    {
                        namespaces.insert(name, *ns_mod);
                    }
                }
            }
            if module.functions.default.is_none() && module.functions.default_is_value {
                for stmt in &module.program.body {
                    let Statement::ExportDefaultDeclaration(export) = stmt else {
                        continue;
                    };
                    if let ExportDefaultDeclarationKind::ClassDeclaration(class) =
                        &export.declaration
                    {
                        if !class.declare {
                            let sym = class
                                .id
                                .as_ref()
                                .and_then(|id| id.symbol_id.get())
                                .unwrap_or_else(|| module.symbols.default_symbol());
                            targets.insert("default", (id, sym));
                        }
                    } else if let Some(expr) = export.declaration.as_expression() {
                        if let Expression::Identifier(ident) = expr.without_parentheses() {
                            let local = ident.name.as_str();
                            if let Some(ImportedName {
                                kind: ImportKind::Component { func, module: def_mod },
                                ..
                            }) = module.imports.get(local)
                            {
                                callables.insert("default", (*func, *def_mod));
                            }
                            if let Some(asset) = self.local_asset(id, local) {
                                assets.insert("default", asset);
                            }
                            if let Some(sym) = module
                                .scoping
                                .find_binding(module.scoping.root_scope_id(), local.into())
                            {
                                let target =
                                    module.import_targets.get(&sym).copied().unwrap_or((id, sym));
                                targets.insert("default", target);
                                if let Some(Binding::ModuleNamespace { module: ns_mod, .. }) =
                                    module.symbols.get(sym)
                                {
                                    namespaces.insert("default", *ns_mod);
                                }
                            }
                        } else {
                            let default_sym = module.symbols.default_symbol();
                            targets.insert("default", (id, default_sym));
                        }
                    }
                }
            }

            for stmt in &module.program.body {
                match stmt {
                    Statement::ExportFromDeclaration(export)
                        if !crate::resolver::is_type_only_reexport(export) =>
                    {
                        let Some(other_id) =
                            self.reexported_module(id, export.source.value.as_str())
                        else {
                            continue;
                        };
                        let other = &self.graph.modules[other_id.index()];
                        for specifier in &export.specifiers {
                            if specifier.export_kind.is_type() {
                                continue;
                            }
                            let src_name = specifier.local.name().as_str();
                            let dst_name = specifier.exported.name().as_str();
                            if let Some(&callable) = other.exported_callables.get(src_name) {
                                callables.insert(dst_name, callable);
                            }
                            if let Some(&target) = other.export_targets.get(src_name) {
                                targets.insert(dst_name, target);
                            }
                            if let Some(&ns_mod) = other.exported_namespaces.get(src_name) {
                                namespaces.insert(dst_name, ns_mod);
                            }
                            if let Some(asset) = other.asset_exports.get(src_name) {
                                assets.insert(dst_name, asset.clone());
                            }
                            if self.styles.names.contains(&(other_id, src_name)) {
                                style_aliases.push((other_id, src_name, dst_name));
                            }
                        }
                    }
                    Statement::ExportAllDeclaration(export_all)
                        if !export_all.export_kind.is_type() =>
                    {
                        let Some(other_id) =
                            self.reexported_module(id, export_all.source.value.as_str())
                        else {
                            continue;
                        };
                        if let Some(exported) = &export_all.exported {
                            namespaces.insert(exported.name().as_str(), other_id);
                        } else if !star_sources.contains(&other_id) {
                            star_sources.push(other_id);
                        }
                    }
                    _ => {}
                }
            }

            // `export * from` contributes, with ES semantics, only the names
            // the module does not export itself -- checked across every table
            // at once, so a local `export const fmt = 5` hides a star `fmt`
            // function too -- and none a local style block already holds.
            // A name two star sources export as different bindings is
            // ambiguous and contributes nothing.
            let mut explicit: HashSet<&'a str> = callables
                .keys()
                .chain(targets.keys())
                .chain(namespaces.keys())
                .chain(assets.keys())
                .copied()
                .collect();
            explicit.extend(module.functions.exported_values.iter().copied());
            explicit.extend(style_aliases.iter().map(|&(_, _, dst)| dst));
            let mut star_names: std::collections::BTreeMap<&'a str, Vec<ModuleId>> =
                std::collections::BTreeMap::new();
            for &other_id in &star_sources {
                let other = &self.graph.modules[other_id.index()];
                let names = other
                    .exported_callables
                    .keys()
                    .chain(other.export_targets.keys())
                    .chain(other.exported_namespaces.keys())
                    .chain(other.asset_exports.keys())
                    .copied()
                    .filter(|&name| name != "default" && !explicit.contains(name))
                    .filter(|&name| {
                        // A style block this module binds itself (declared
                        // or imported) -- not one an earlier star merged in.
                        !(self.styles.names.contains(&(id, name))
                            && module
                                .scoping
                                .find_binding(module.scoping.root_scope_id(), name.into())
                                .is_some())
                    });
                for name in names {
                    let sources = star_names.entry(name).or_default();
                    if !sources.contains(&other_id) {
                        sources.push(other_id);
                    }
                }
            }
            let binding_of = |other_id: ModuleId, name: &str| {
                let other = &self.graph.modules[other_id.index()];
                (
                    other.export_targets.get(name).copied(),
                    other.exported_namespaces.get(name).copied(),
                    other
                        .exported_callables
                        .get(name)
                        .map(|&(func, def_mod)| (func as *const Function<'a>, def_mod)),
                    other.asset_exports.get(name).cloned(),
                )
            };
            for (name, sources) in star_names {
                let Some((&first, rest)) = sources.split_first() else {
                    continue;
                };
                let binding = binding_of(first, name);
                if rest.iter().any(|&other_id| binding_of(other_id, name) != binding) {
                    continue;
                }
                let other = &self.graph.modules[first.index()];
                if let Some(&callable) = other.exported_callables.get(name) {
                    callables.insert(name, callable);
                }
                if let Some(&target) = other.export_targets.get(name) {
                    targets.insert(name, target);
                }
                if let Some(&ns_mod) = other.exported_namespaces.get(name) {
                    namespaces.insert(name, ns_mod);
                }
                if let Some(asset) = other.asset_exports.get(name) {
                    assets.insert(name, asset.clone());
                }
                if self.styles.names.contains(&(first, name)) {
                    style_aliases.push((first, name, name));
                }
            }
        }

        for (from_mod, src_block, dst_block) in style_aliases {
            self.styles.names.insert((id, dst_block));
            self.alias_stylesheet(from_mod, src_block, id, dst_block);
        }

        let module = &mut self.graph.modules[id.index()];
        module.exported_callables = callables;
        module.export_targets = targets;
        module.exported_namespaces = namespaces;
        module.asset_exports = assets;
    }

    /// The asset the top-level name `local` of module `id` is, when it is
    /// the binding of an import of one: an image, or a JSON default (which
    /// seeded the state key it names).
    fn local_asset(&self, id: ModuleId, local: &str) -> Option<AssetExport> {
        let module = &self.graph.modules[id.index()];
        let imported = module.imports.get(local)?;
        if let ImportKind::NativeView(component) = imported.kind {
            return Some(AssetExport::NativeView(component.to_owned()));
        }
        if matches!(imported.kind, ImportKind::Image) {
            // Already the canonical source (`process_import_declaration`).
            return Some(AssetExport::Image(imported.source.to_owned()));
        }
        if !imported.source.ends_with(".json") {
            return None;
        }
        let symbol = module.scoping.find_binding(module.scoping.root_scope_id(), local.into())?;
        match module.symbols.get(symbol)? {
            Binding::StateValue { key } => Some(AssetExport::State(key.clone())),
            _ => None,
        }
    }

    /// Binds what an import declaration names to the module's exports -- a
    /// default specifier to the default export, a named specifier to the
    /// export of that name, a namespace specifier to the module namespace --
    /// each under its local name. Nothing else of the module enters this
    /// file's scope. A specifier that names no function export is remembered
    /// so that using it as a tag says why it is unknown, and every function
    /// the module declares is remembered so that a tag naming one from
    /// outside the module says how to import it. With `package_component`, the
    /// module is a native view package's, and a specifier for that component
    /// (or the default) is left as it is.
    pub(super) fn bind_module_imports(
        &mut self,
        import_decl: &'a ImportDeclaration<'a>,
        source: &'a str,
        module: ModuleId,
        importer: ModuleId,
        package_component: Option<&str>,
    ) {
        let mut bound: Vec<(
            &'a str,
            Option<SymbolId>,
            Binding<'a>,
            ImportKind<'a>,
            Option<(ModuleId, SymbolId)>,
        )> = Vec::new();
        // Asset exports bind as a direct import of the asset would: an image
        // to its source-root path, a JSON default seeding the state key of
        // its local name.
        let mut images: Vec<(&'a str, Option<SymbolId>, &'a str)> = Vec::new();
        let mut json_seeds: Vec<(&'a str, Option<SymbolId>, PathBuf)> = Vec::new();
        if let Some(specifiers) = &import_decl.specifiers {
            for specifier in specifiers {
                let (local, imported) = match specifier {
                    ImportDeclarationSpecifier::ImportDefaultSpecifier(default) => {
                        (&default.local, "default")
                    }
                    ImportDeclarationSpecifier::ImportSpecifier(named) => {
                        if named.import_kind.is_type() {
                            continue;
                        }
                        (&named.local, named.imported.name().as_str())
                    }
                    ImportDeclarationSpecifier::ImportNamespaceSpecifier(ns) => {
                        bound.push((
                            ns.local.name.as_str(),
                            ns.local.symbol_id.get(),
                            Binding::ModuleNamespace { source: source.to_string(), module },
                            ImportKind::Opaque,
                            None,
                        ));
                        continue;
                    }
                };
                if package_component.is_some_and(|c| is_package_component(imported, c)) {
                    continue;
                }
                if let Some(asset) =
                    self.graph.modules[module.index()].asset_exports.get(imported).cloned()
                {
                    match asset {
                        AssetExport::Image(source) => {
                            let source: &'a str = self.allocator.alloc_str(&source);
                            images.push((local.name.as_str(), local.symbol_id.get(), source));
                        }
                        AssetExport::NativeView(component) => {
                            let comp_alloc: &'a str = self.allocator.alloc_str(&component);
                            bound.push((
                                local.name.as_str(),
                                local.symbol_id.get(),
                                Binding::Import { source: source.to_string() },
                                ImportKind::NativeView(comp_alloc),
                                None,
                            ));
                        }
                        AssetExport::Json(path) => {
                            json_seeds.push((local.name.as_str(), local.symbol_id.get(), path));
                        }
                        AssetExport::State(key) => bound.push((
                            local.name.as_str(),
                            local.symbol_id.get(),
                            Binding::StateValue { key },
                            ImportKind::Opaque,
                            None,
                        )),
                    }
                    continue;
                }
                if let Some(&ns_mod) =
                    self.graph.modules[module.index()].exported_namespaces.get(imported)
                {
                    bound.push((
                        local.name.as_str(),
                        local.symbol_id.get(),
                        Binding::ModuleNamespace { source: source.to_string(), module: ns_mod },
                        ImportKind::Opaque,
                        None,
                    ));
                    continue;
                }
                let resolved =
                    self.graph.modules[module.index()].exported_callables.get(imported).copied();
                let target =
                    self.graph.modules[module.index()].export_targets.get(imported).copied();
                let functions = &self.graph.modules[module.index()].functions;
                let reason = if imported == "default" {
                    if target.is_some() || functions.default_is_value {
                        UnresolvedReason::NotAFunction
                    } else {
                        UnresolvedReason::Missing
                    }
                } else if functions.declared.contains_key(imported) {
                    UnresolvedReason::Private
                } else if target.is_some() || functions.exported_values.contains(imported) {
                    UnresolvedReason::NotAFunction
                } else {
                    UnresolvedReason::Missing
                };
                let binding = match resolved {
                    // A component to this file if the defining module's own
                    // table says so, or if this file writes it as a tag; an
                    // imported helper otherwise -- called, not rendered.
                    Some((func, def_mod)) => {
                        let component_of_module = declared_symbol(func)
                            .and_then(|symbol| {
                                self.graph.modules[def_mod.index()].symbols.get(symbol)
                            })
                            .is_some_and(|binding| matches!(binding, Binding::Component { .. }));
                        if component_of_module
                            || self.graph.modules[importer.index()]
                                .tags
                                .contains(local.name.as_str())
                        {
                            Binding::Component { func, module: def_mod }
                        } else {
                            Binding::Helper
                        }
                    }
                    None => Binding::Import { source: source.to_string() },
                };
                let kind = match resolved {
                    Some((func, def_mod)) => ImportKind::Component { func, module: def_mod },
                    None => ImportKind::Unresolved(UnresolvedImport {
                        imported: imported.to_string(),
                        source: source.to_string(),
                        reason,
                        available: Vec::new(),
                    }),
                };
                let target = target.or_else(|| {
                    resolved.and_then(|(func, def_mod)| declared_symbol(func).map(|s| (def_mod, s)))
                });
                bound.push((local.name.as_str(), local.symbol_id.get(), binding, kind, target));
            }
        }
        let functions = &self.graph.modules[module.index()].functions;
        let mut names: Vec<(&'a str, ModuleName<'a>)> = functions
            .declared
            .iter()
            .map(|(&name, &func)| {
                let (is_default, exported_as) = functions.reach(func);
                (name, ModuleName { func, module, source, is_default, exported_as })
            })
            .collect();
        for (&exported_name, &(func, def_mod)) in
            &self.graph.modules[module.index()].exported_callables
        {
            if exported_name != "default" && !names.iter().any(|(n, _)| *n == exported_name) {
                names.push((
                    exported_name,
                    ModuleName {
                        func,
                        module: def_mod,
                        source,
                        is_default: false,
                        exported_as: Some(exported_name),
                    },
                ));
            }
        }
        let importer = &mut self.graph.modules[importer.index()];
        for (local, symbol, binding, kind, target) in bound {
            if let Some(symbol) = symbol {
                if let Binding::ModuleNamespace { module: ns_mod, .. } = &binding {
                    if !importer.imported_modules.contains(ns_mod) {
                        importer.imported_modules.push(*ns_mod);
                    }
                }
                importer.symbols.set(symbol, binding);
                if let Some((target_mod, target_sym)) = target {
                    importer.import_targets.insert(symbol, (target_mod, target_sym));
                    if !importer.imported_modules.contains(&target_mod) {
                        importer.imported_modules.push(target_mod);
                    }
                }
            }
            importer.imports.insert(local, ImportedName { source, kind });
        }
        for (local, symbol, written) in images {
            if let Some(symbol) = symbol {
                importer.symbols.set(symbol, Binding::ImageAsset { source: written.to_string() });
            }
            importer
                .imports
                .insert(local, ImportedName { source: written, kind: ImportKind::Image });
        }
        for (name, module_name) in names {
            importer.module_names.entry(name).or_insert(module_name);
        }
        if !importer.imported_modules.contains(&module) {
            importer.imported_modules.push(module);
        }
        for (local, symbol, path) in json_seeds {
            self.seed_json_state(Some((local, symbol)), source, &path, import_decl.span);
        }
    }

    fn local_name_of_export<'b>(&self, module: ModuleId, exported: &'b str) -> &'b str
    where
        'a: 'b,
    {
        let module = &self.graph.modules[module.index()];
        module
            .program
            .body
            .iter()
            .filter_map(|stmt| match stmt {
                Statement::ExportNamedDeclaration(export) if !export.export_kind.is_type() => {
                    Some(export.specifiers.iter())
                }
                _ => None,
            })
            .flatten()
            .filter(|specifier| !specifier.export_kind.is_type())
            .find(|specifier| specifier.exported.name().as_str() == exported)
            .map_or(exported, |specifier| specifier.local.name().as_str())
    }

    /// The top-level symbol of `module` that it exports as the value
    /// `exported`: `export const exported = …`, or the local an
    /// `export { local as exported }` names.
    fn exported_value_symbol(&self, module: ModuleId, exported: &str) -> Option<SymbolId> {
        let local = self.local_name_of_export(module, exported);
        let module = &self.graph.modules[module.index()];
        module.scoping.find_binding(module.scoping.root_scope_id(), local.into())
    }
}

/// Content-addressed parsed-module cache (plan item T4.2).
///
/// Keyed by `(hash64(source_type, source), source.len())` and verified by exact
/// `cached.source == source` equality on lookup so collisions cannot happen and
/// any edit to an imported file automatically misses. Modules with syntax or
/// limit violations are never cached so their diagnostics always carry the
/// caller's exact path and spans.
pub(super) enum ModuleScoping<'a> {
    Owned(oxc_semantic::Scoping),
    Borrowed(&'a oxc_semantic::Scoping),
}

impl<'a> std::ops::Deref for ModuleScoping<'a> {
    type Target = oxc_semantic::Scoping;
    #[inline]
    fn deref(&self) -> &oxc_semantic::Scoping {
        match self {
            ModuleScoping::Owned(s) => s,
            ModuleScoping::Borrowed(s) => s,
        }
    }
}

struct CachedModule {
    source: &'static str,
    program: &'static Program<'static>,
    scoping: oxc_semantic::Scoping,
    functions: ModuleFunctions<'static>,
    tags: HashSet<&'static str>,
    /// Declared last on purpose. Rust drops struct fields in declaration
    /// order, and every field above borrows from this arena; keeping it
    /// last means a `CachedModule` that loses a cache race (see
    /// `get_or_parse_cached_module`) releases its borrowers before the
    /// memory they point into, rather than relying on those borrowers
    /// happening to have trivial `Drop` impls.
    _allocator: oxc_allocator::Allocator,
}

// SAFETY: Every pointer inside `CachedModule` borrows from `_allocator`, which
// is owned by the leaked `Box<CachedModule>` and never mutated after creation.
unsafe impl Send for CachedModule {}
unsafe impl Sync for CachedModule {}

const MAX_CACHED_MODULES: usize = 256;

static PARSED_MODULE_CACHE: std::sync::OnceLock<
    std::sync::Mutex<HashMap<(u64, usize), &'static CachedModule>>,
> = std::sync::OnceLock::new();

fn module_cache_key(source: &str, source_type: SourceType) -> (u64, usize) {
    use std::hash::{Hash, Hasher};
    let mut hasher = aether_common::Fnv1aHasher64::new();
    source.as_bytes().hash(&mut hasher);
    source_type.is_typescript().hash(&mut hasher);
    source_type.is_jsx().hash(&mut hasher);
    source_type.is_module().hash(&mut hasher);
    (hasher.finish(), source.len())
}

fn get_or_parse_cached_module(
    source: &str,
    source_type: SourceType,
) -> Option<&'static CachedModule> {
    let key = module_cache_key(source, source_type);
    let cache = PARSED_MODULE_CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(&cached) = guard.get(&key) {
            if cached.source == source {
                return Some(cached);
            }
        }
        if guard.len() >= MAX_CACHED_MODULES {
            return None;
        }
    }
    if prescan::check_source(source).is_err() {
        return None;
    }
    let allocator = oxc_allocator::Allocator::default();
    let static_source: &'static str =
        unsafe { std::mem::transmute::<&str, &'static str>(allocator.alloc_str(source)) };
    let parsed = Parser::new(&allocator, static_source, source_type).parse();
    if !parsed.diagnostics.is_empty() {
        return None;
    }
    if limits::check_program(&parsed.program).is_err() {
        return None;
    }
    let static_program: &'static Program<'static> = unsafe {
        std::mem::transmute::<&Program<'_>, &'static Program<'static>>(
            allocator.alloc(parsed.program),
        )
    };
    let scoping =
        oxc_semantic::SemanticBuilder::new().build(static_program).semantic.into_scoping();
    let default_symbol = SymbolId::from_usize(scoping.symbols_len());
    let tags = components::jsx_tag_names(static_program);
    let static_allocator: &'static oxc_allocator::Allocator = unsafe {
        std::mem::transmute::<&oxc_allocator::Allocator, &'static oxc_allocator::Allocator>(
            &allocator,
        )
    };
    let functions = ModuleFunctions::collect(static_program, static_allocator, default_symbol);
    let entry: &'static CachedModule = Box::leak(Box::new(CachedModule {
        _allocator: allocator,
        source: static_source,
        program: static_program,
        scoping,
        functions,
        tags,
    }));
    if let Ok(mut guard) = cache.lock() {
        if let Some(&existing) = guard.get(&key) {
            if existing.source == source {
                // SAFETY: `entry` was just allocated via `Box::leak` above and has not escaped.
                unsafe {
                    drop(Box::from_raw(entry as *const CachedModule as *mut CachedModule));
                }
                return Some(existing);
            }
        }
        if guard.len() < MAX_CACHED_MODULES {
            guard.insert(key, entry);
            return Some(entry);
        }
    }
    // SAFETY: `entry` was not inserted into the cache and has not escaped to any caller.
    unsafe {
        drop(Box::from_raw(entry as *const CachedModule as *mut CachedModule));
    }
    None
}

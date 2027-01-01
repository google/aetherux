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

//! The TypeScript a native view package exports next to its component: the
//! manifest's `module` (native_views/README.md §8.5). It joins the module graph
//! as an imported file does, so its hooks inline and its helpers are hoisted by
//! the same code; what is here finds it, keeps the component's name for the
//! native view, and says what the package exports when a name is wrong.

use super::*;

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

impl<'a> Lowerer<'a> {
    /// Whether `import_decl` takes anything from the package's `module`: a name
    /// that is neither the component nor only a type, or the whole namespace.
    /// A package's module is read only then, so importing just the component
    /// costs what it always did.
    pub(super) fn imports_from_package_module(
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
    pub(super) fn load_package_module(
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
    pub(super) fn load_local_package_module(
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
    pub(super) fn bind_package_module_imports(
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
    pub(super) fn reexport_package(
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
}

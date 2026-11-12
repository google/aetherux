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

//! An app's web host functions (`src/host_functions/web.ts`,
//! apps/aetherux/src/docs/host_functions.md) as the classic script the
//! bundler ships as `_aether/scripts/host_functions.<hash>.js`.
//!
//! The file is one self-contained module: type-only imports, any local
//! helpers, and `export default { id: {run, allowUntrusted?} }`. The
//! TypeScript is stripped (as the script fold strips a route's), the default
//! export becomes a local, and the script registers each entry with
//! `Aether.host.register` when it runs. There is no bundling: a value import
//! is refused rather than silently dropped, because the page would then call
//! a function that is not there.

use super::super::*;
use super::emit;
use super::fold::unwrap_wrappers;
use super::shapes::Shapes;
use oxc_allocator::{TakeIn, Vec as ArenaVec};
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_syntax::scope::ScopeFlags;

/// The local the default export is assigned to.
const DEFAULT_LOCAL: &str = "__ae_host_functions";

/// Registers every entry of the default export. `AetherPlugins.actions` is
/// installed when the runtime bundle evaluates, which (module scripts run in
/// document order) is before this script; `Aether.host` exists only after
/// boot. Registering before boot is fine: the registry is the runtime's
/// module state, and nothing can call a host function before boot.
const INSTALL: &str = r#"  var host = (window.AetherPlugins && window.AetherPlugins.actions &&
      window.AetherPlugins.actions.host) || (window.Aether && window.Aether.host);
  var install = function (h) {
    Object.keys(__ae_host_functions || {}).forEach(function (id) {
      var def = __ae_host_functions[id];
      if (!def || typeof def.run !== 'function') {
        console.warn('[Aether] host function ' + JSON.stringify(id) + ' has no run(); skipped.');
        return;
      }
      h.register(id, def.run, {allowUntrusted: def.allowUntrusted === true});
    });
  };
  if (host && typeof host.register === 'function') {
    install(host);
  } else {
    window.addEventListener('aether:boot', function () {
      var h = window.AetherPlugins && window.AetherPlugins.actions &&
          window.AetherPlugins.actions.host;
      if (h) install(h);
    }, {once: true});
  }"#;

/// Compiles the text of `src/host_functions/web.ts` to the script the page
/// loads. Errors name the line of the construct that cannot be shipped.
pub fn compile_web_host_functions(source: &str) -> Result<String, String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::ts()).parse();
    if parsed.panicked || !parsed.diagnostics.is_empty() {
        let first = parsed.diagnostics.first().map(|e| e.to_string()).unwrap_or_default();
        return Err(format!("host_functions/web.ts does not parse: {first}"));
    }
    let sh = Shapes::new(&allocator);
    let mut program = parsed.program;
    let line_of = |span: Span| source[..span.start as usize].matches('\n').count() + 1;

    let mut body = sh.vec();
    let mut saw_default = false;
    for stmt in program.body.take_in(&&allocator) {
        let stmt_span = stmt.span();
        match stmt {
            Statement::ImportDeclaration(import) => {
                let type_only = import.import_kind.is_type()
                    || import.specifiers.as_ref().is_some_and(|specs| {
                        !specs.is_empty()
                            && specs.iter().all(|s| match s {
                                ImportDeclarationSpecifier::ImportSpecifier(s) => {
                                    s.import_kind.is_type()
                                }
                                _ => false,
                            })
                    });
                if !type_only {
                    return Err(format!(
                        "host_functions/web.ts line {}: only `import type` is supported; the \
                         file is shipped on its own, so put helpers in the file itself",
                        line_of(import.span)
                    ));
                }
            }
            Statement::ExportDefaultDeclaration(decl) => {
                if saw_default {
                    return Err("host_functions/web.ts has two default exports".to_string());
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
                        "host_functions/web.ts line {}: the default export must be an object \
                         of host functions (`export default {{...}} satisfies HostFunctions`)",
                        line_of(span)
                    ));
                };
                unwrap_wrappers(&mut value);
                body.push(Statement::new_expression_statement(
                    span,
                    sh.assign_named(DEFAULT_LOCAL, value),
                    &sh,
                ));
            }
            Statement::ExportNamedDeclaration(decl) if decl.export_kind.is_type() => {}
            Statement::ExportDeclaration(decl) if decl.declaration.is_typescript_syntax() => {}
            Statement::ExportDeclaration(_) | Statement::ExportNamedDeclaration(_) => {
                return Err(format!(
                    "host_functions/web.ts line {}: only the default export is used; drop \
                     `export` from other declarations",
                    line_of(stmt_span)
                ));
            }
            Statement::ExportAllDeclaration(_)
            | Statement::ExportFromDeclaration(_)
            | Statement::TSExportAssignment(_) => {
                return Err(format!(
                    "host_functions/web.ts line {}: re-exports are not supported",
                    line_of(stmt_span)
                ));
            }
            other => body.push(other),
        }
    }
    if !saw_default {
        return Err(
            "host_functions/web.ts has no default export; export an object of host functions"
                .to_string(),
        );
    }

    let mut strip = StripTypes { error: None, source, label: "host_functions/web.ts" };
    strip.visit_statements(&mut body);
    if let Some(err) = strip.error {
        return Err(err);
    }
    let text = emit::program_text(sh, body, 1);
    Ok(format!(
        "// Generated from src/host_functions/web.ts by the Aether bundler.\n\
         (function () {{\n  'use strict';\n  var {DEFAULT_LOCAL};\n{text}\n{INSTALL}\n}})();\n"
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
        return Err(err);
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
    error: Option<String>,
    source: &'s str,
    label: &'s str,
}

impl StripTypes<'_> {
    fn refuse(&mut self, span: Span, what: &str) {
        if self.error.is_none() {
            let line = self.source[..span.start as usize].matches('\n').count() + 1;
            self.error = Some(format!("{} line {line}: {what} is not supported", self.label));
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
}

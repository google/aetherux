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

//! The symbol table (plan item 3.2): what the compiler knows about each
//! binding of each module, by `SymbolId`.
//!
//! `oxc_semantic` resolves every `IdentifierReference` of a module to the
//! `SymbolId` of the declaration it names, or to none (a global, or a state
//! key read at run time). The compiler's own knowledge -- that `count` is a
//! state value and `setCount` its setter, that `Header` is a component to
//! inline and `title` a prop of the component being inlined -- used to live
//! in a dozen `HashMap<String, _>` fields keyed by bare name, filled as the
//! passes ran and never cleared, so a name bound in one component was
//! "known" in every other, and a local shadowing a state value was
//! invisible. Here each fact is recorded against the symbol it is about, in
//! the module that declares it ([`Module::symbols`]), and read back through
//! the reference that names it ([`Lowerer::binding_of_in`]) or, for a
//! caller that only has a name, through the lexical scope chain of the
//! function bodies being lowered ([`Lowerer::binding_named`]).
//!
//! The table is filled where each fact is learned: import declarations
//! (`modules.rs`), the route's statement pass and `classify_module_variables`
//! (`lower.rs`, `components.rs`), the top level of an imported module
//! (`modules.rs`), hook declarations (`hooks.rs`), body constants and props
//! at inlining (`lower.rs`, `props.rs`, `components.rs`) and `ref={..}`
//! attributes (`attrs.rs`). A component's hooks run once per inlining and
//! their entries are rewritten each time, exactly as the name maps were, so
//! a consumer reading during that inlining sees that inlining's targets.
//!
//! Every consumer that decides what a name is reads the table (plan item
//! 3.3): the expression lowerer through [`Resolve`], command and
//! attribute lowering through the typed readers below
//! (`state_key_named`, `attached_node_named`, ...), the `AE1051` audit by
//! symbol, and the script tier (plan item 5.5): the fold
//! (`lower/script/fold.rs`) resolves a free name through the reference's
//! own declaration (`binding_of_in`), and the module assembly reads the
//! router aliases, the camera requests and the setters off
//! `bindings_named`. No name map is left on `Lowerer`.

use super::*;
use std::fmt;

/// What one binding is to the compiler. A symbol with no entry is a plain
/// JavaScript binding the compiler has nothing to say about -- a callback
/// parameter, a `let` in a helper, a name it does not track -- which lowers
/// as itself.
#[derive(Clone)]
pub(crate) enum Binding<'a> {
    /// A value read from the state store under `key` at run time: a
    /// `useState` value and its prefixed kin (`session.`, `storage.`,
    /// `_opt_`), a `useQuery` row set (`<id>`) and its `_loading` /
    /// `_error` flags, `useMedia` (`sys.media.<hash>`), `useTheme`
    /// (`sys.theme`), `useExperiment` (`sys.experiments.<flag>`),
    /// `useActionState`'s pending flag, `useCameraPermissions`' status, or a
    /// JSON import's default binding.
    StateValue { key: String },
    /// A `useState`-family setter: a call becomes a `SetState` of `key`.
    StateSetter { key: String },
    /// `useRef()`; `target` is the id of the node it was attached to with
    /// `ref={..}`, empty until then.
    Ref { target: String },
    /// `useAudio(id)` / `useVideo(id)`: playback control of node `target`.
    Media { target: String },
    /// `useDialog(id)`.
    Dialog { target: String },
    /// `useRouter()` / `useNavigate()`.
    Router(RouterHookKind),
    /// `useTranslation()`'s `i18n` handle (or the whole return value), or
    /// `import i18n from 'i18next'`.
    I18n,
    /// `useTranslation()`'s `ready` flag, which folds to `true`.
    I18nReady,
    /// `useTranslation()`'s `t` function, or `import { t } from 'i18next'`.
    I18nT(I18nScope),
    /// `const [rows, { refetch }] = useQuery(id)`: a call becomes a
    /// `FetchResource` of `resource`.
    ResourceRefetch { resource: String },
    /// `const [status, request] = useCameraPermissions()`: a call becomes a
    /// `RequestPermission` whose answer lands in `target_state_key`.
    CameraPermissionRequest { target_state_key: Option<String> },
    /// `const [entity, updateEntity] = useEntity(entityType, id)`: a call
    /// becomes a `PatchEntities` field-merge / add for `(entity_type, id_expr)`.
    EntityUpdater { entity_type: String, id_expr: ProtoExpr },
    /// `const [entity, updateEntity, removeEntity] = useEntity(entityType, id)`:
    /// a call becomes a `PatchEntities` whole-entity removal for
    /// `(entity_type, id_expr)`.
    EntityRemover { entity_type: String, id_expr: ProtoExpr },
    /// `const { signIn, signOut, switchAccount, refresh } = useAuth()`: a call
    /// becomes a `COMMAND_TYPE_AUTH` with `op`.
    AuthAction(layout_rust_proto::auth_params::Op),
    /// `const { requestPermission, register, unregister } = useNotifications()`:
    /// a call becomes a `COMMAND_TYPE_NOTIFICATIONS` with `op`.
    NotificationsAction(layout_rust_proto::notifications_params::Op),
    /// `import logo from './logo.png'`.
    ImageAsset { source: String },
    /// An import that binds nothing the compiler inlines: a package, a
    /// module that could not be read, or a relative import whose module
    /// exports nothing of that name as a function declaration.
    Import { source: String },
    /// `import * as ns from './module'` or `import { ns } from './barrel'`
    /// where `barrel` has `export * as ns from './module'`.
    ModuleNamespace { source: String, module: ModuleId },
    /// A function declaration inlined where its tag is written: a top-level
    /// function of `module` (the screen's own included), or an import bound
    /// to one.
    Component { func: &'a Function<'a>, module: ModuleId },
    /// A component in a shape the inliner does not take: an arrow or
    /// function expression bound with `const`, or a declaration nested in
    /// another component's body (AE1047 says which).
    ComponentExpr,
    /// A function that is not a component. In the route and in component
    /// bodies it is hoisted into the script module and published; at the
    /// top level of an imported module, and as an import specifier bound to
    /// one, it is classified and not (yet) hoisted -- Stage 4's module-level
    /// pass decides what an imported module contributes to the script.
    Helper,
    /// A module-level `const` that is not a function, with its initializer:
    /// inlined by the expression lowerer, published on `Aether.helpers`.
    ModuleValue { init: Option<&'a Expression<'a>> },
    /// `const styles = StyleSheet.create({..})` at module level, with the
    /// call.
    StyleSheet { init: &'a Expression<'a> },
    /// A parameter of a component being inlined, or a name destructured
    /// from one; its value is in the call's frame.
    Prop,
    /// A constant of a component body, bound in the body's frame.
    BodyConst,
}

impl fmt::Debug for Binding<'_> {
    /// Short, and without the AST: `Component(fn Header, module 1)`, not
    /// the function.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StateValue { key } => write!(f, "StateValue({key})"),
            Self::StateSetter { key } => write!(f, "StateSetter({key})"),
            Self::Ref { target } => write!(f, "Ref({target})"),
            Self::Media { target } => write!(f, "Media({target})"),
            Self::Dialog { target } => write!(f, "Dialog({target})"),
            Self::Router(kind) => write!(f, "Router({kind:?})"),
            Self::I18n => f.write_str("I18n"),
            Self::I18nReady => f.write_str("I18nReady"),
            Self::I18nT(_) => f.write_str("I18nT"),
            Self::ResourceRefetch { resource } => write!(f, "ResourceRefetch({resource})"),
            Self::CameraPermissionRequest { target_state_key } => {
                write!(f, "CameraPermissionRequest({target_state_key:?})")
            }
            Self::EntityUpdater { entity_type, .. } => write!(f, "EntityUpdater({entity_type})"),
            Self::EntityRemover { entity_type, .. } => write!(f, "EntityRemover({entity_type})"),
            Self::AuthAction(op) => write!(f, "AuthAction({op:?})"),
            Self::NotificationsAction(op) => write!(f, "NotificationsAction({op:?})"),
            Self::ImageAsset { source } => write!(f, "ImageAsset({source})"),
            Self::Import { source } => write!(f, "Import({source})"),
            Self::ModuleNamespace { source, module } => {
                write!(f, "ModuleNamespace({source}, module {})", module.index())
            }
            Self::Component { func, module } => {
                let name = func.id.as_ref().map_or("", |id| id.name.as_str());
                write!(f, "Component(fn {name}, module {})", module.index())
            }
            Self::ComponentExpr => f.write_str("ComponentExpr"),
            Self::Helper => f.write_str("Helper"),
            Self::ModuleValue { init } => {
                write!(f, "ModuleValue({})", if init.is_some() { "init" } else { "no init" })
            }
            Self::StyleSheet { init } => {
                let styles = match init.without_parentheses() {
                    Expression::CallExpression(call) => {
                        match call.arguments.first().and_then(|a| a.as_expression()) {
                            Some(Expression::ObjectExpression(obj)) => obj.properties.len(),
                            _ => 0,
                        }
                    }
                    _ => 0,
                };
                write!(f, "StyleSheet({styles} styles)")
            }
            Self::Prop => f.write_str("Prop"),
            Self::BodyConst => f.write_str("BodyConst"),
        }
    }
}

/// The bindings of one module, indexed by the `SymbolId`s of its `Scoping`,
/// plus one synthetic slot for an anonymous `export default` declaration.
pub(super) struct ModuleSymbols<'a> {
    bindings: Vec<Option<Binding<'a>>>,
    default_symbol: SymbolId,
}

impl<'a> ModuleSymbols<'a> {
    /// One empty slot per symbol `scoping` declared, plus one synthetic slot
    /// at the end for an anonymous `export default`.
    pub(super) fn new(scoping: &oxc_semantic::Scoping) -> Self {
        let len = scoping.symbols_len();
        Self { bindings: vec![None; len + 1], default_symbol: SymbolId::from_usize(len) }
    }

    /// The synthetic symbol representing an anonymous `export default` of this
    /// module.
    #[inline]
    pub(super) fn default_symbol(&self) -> SymbolId {
        self.default_symbol
    }

    /// What `symbol` is, if the compiler has classified it.
    pub(super) fn get(&self, symbol: SymbolId) -> Option<&Binding<'a>> {
        self.bindings.get(symbol.index()).and_then(Option::as_ref)
    }

    /// Records what `symbol` is, replacing any earlier classification.
    pub(super) fn set(&mut self, symbol: SymbolId, binding: Binding<'a>) {
        if let Some(slot) = self.bindings.get_mut(symbol.index()) {
            *slot = Some(binding);
        }
    }

    /// Every classified binding declared in `scoping`, in symbol order.
    pub(super) fn iter(&self) -> impl Iterator<Item = (SymbolId, &Binding<'a>)> {
        self.bindings[..self.default_symbol.index()].iter().enumerate().filter_map(
            |(index, slot)| slot.as_ref().map(|binding| (SymbolId::from_usize(index), binding)),
        )
    }

    fn iter_mut(&mut self) -> impl Iterator<Item = &mut Binding<'a>> {
        self.bindings.iter_mut().filter_map(Option::as_mut)
    }
}

/// The symbol a function declaration binds its name to; `None` for an
/// anonymous function (`export default function () {}`).
pub(super) fn declared_symbol(func: &Function<'_>) -> Option<SymbolId> {
    func.id.as_ref().and_then(|id| id.symbol_id.get())
}

/// The body a name not declared in `body` is looked up in next: for a
/// component entered through a call, only its lexical enclosing component
/// body (if nested inside another component); otherwise the body it was
/// entered from.
fn next_body_in_sight(body: &Body) -> Option<BodyId> {
    if body.params.is_some() {
        body.lexical_parent
    } else {
        body.parent.body
    }
}

impl<'a> Lowerer<'a> {
    /// Records what `symbol`, declared in the current module, is. `None` --
    /// a binding `oxc_semantic` did not annotate, which a synthesized node's
    /// is -- records nothing.
    pub(super) fn classify(&mut self, symbol: Option<SymbolId>, binding: Binding<'a>) {
        self.classify_in(self.walk.module, symbol, binding);
    }

    /// [`Self::classify`] for a symbol of `module`.
    pub(super) fn classify_in(
        &mut self,
        module: ModuleId,
        symbol: Option<SymbolId>,
        binding: Binding<'a>,
    ) {
        if let Some(symbol) = symbol {
            self.graph.modules[module.index()].symbols.set(symbol, binding);
        }
    }

    /// Whether `symbol`, of the current module, is classified as a
    /// stylesheet. The stylesheet pass runs first over a statement and the
    /// value classifications after it (`classify_module_variables`, a body
    /// constant) leave what it found alone.
    pub(super) fn is_stylesheet(&self, symbol: Option<SymbolId>) -> bool {
        symbol
            .and_then(|symbol| self.module().symbols.get(symbol))
            .is_some_and(|binding| matches!(binding, Binding::StyleSheet { .. }))
    }

    /// The symbol `ident`, written in the current module, names; `None` for
    /// a global, an undeclared name, or a synthesized node.
    pub(super) fn symbol_of(&self, ident: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.module().scoping.get_reference(ident.reference_id.get()?).symbol_id()
    }

    // The readers.

    /// What `ident`, written in `module`, names -- if it names a declaration
    /// the compiler has classified.
    ///
    /// The lowerer resolves by *name* through the view a value was written
    /// in ([`Self::binding_named_within`]): it is handed expressions
    /// substituted from other modules, and a name plus the body it is read
    /// in is what every consumer has. The reference ids of one module's AST
    /// index that module's `Scoping` and no other's, so an expression
    /// substituted from another module -- a prop's value, written at the
    /// call site -- must be resolved against the module it was written in:
    /// `bodies[view.body].module` for the view the value carries. The script
    /// fold resolves every name it rewrites through it (`script/fold.rs`,
    /// `binding`). A `useState`-family name of an inlined component is the
    /// binding of the instance being lowered ([`Self::instance_binding`]).
    pub(super) fn binding_of_in(
        &self,
        module: ModuleId,
        ident: &IdentifierReference<'_>,
    ) -> Option<&Binding<'a>> {
        self.binding_of_in_view(module, ident, self.scope.view.body)
    }

    pub(super) fn binding_of_in_view(
        &self,
        module: ModuleId,
        ident: &IdentifierReference<'_>,
        body: Option<BodyId>,
    ) -> Option<&Binding<'a>> {
        let table = &self.graph.modules[module.index()];
        let symbol = table.scoping.get_reference(ident.reference_id.get()?).symbol_id()?;
        self.instance_binding_in_view(module, symbol, body).or_else(|| table.symbols.get(symbol))
    }

    /// What `symbol` of `module` is for the instance of its component being
    /// lowered: the `(body, symbol)` entry of the live body of `module`
    /// that bound it. When `view_body` is provided, walks the `view_body`
    /// chain first so multiple instances of a custom hook within the same
    /// component resolve to their respective hook body instance before falling
    /// back to the most recent live body.
    pub(super) fn instance_binding(
        &self,
        module: ModuleId,
        symbol: SymbolId,
    ) -> Option<&Binding<'a>> {
        self.instance_binding_in_view(module, symbol, self.scope.view.body)
    }

    pub(super) fn instance_binding_in_view(
        &self,
        module: ModuleId,
        symbol: SymbolId,
        view_body: Option<BodyId>,
    ) -> Option<&Binding<'a>> {
        if self.scope.instance_state.is_empty() {
            return None;
        }
        let mut cur = view_body;
        while let Some(body_id) = cur {
            if let Some(body) = self.scope.bodies.get(body_id.index()) {
                if body.module == module {
                    if let Some(binding) = self.scope.instance_state.get(&(body_id, symbol)) {
                        return Some(binding);
                    }
                }
                cur = next_body_in_sight(body);
            } else {
                break;
            }
        }
        self.scope.bodies.iter().enumerate().rev().find_map(|(index, body)| {
            (body.module == module)
                .then(|| self.scope.instance_state.get(&(BodyId::new(index), symbol)))
                .flatten()
        })
    }

    /// Whether `symbol` of `module` is a `useState`-family name of an
    /// inlined component: one binding per instance, none module-wide.
    pub(super) fn is_instance_symbol(&self, module: ModuleId, symbol: SymbolId) -> bool {
        self.scope.instance_symbols.contains(&(module, symbol))
    }

    /// What `name` resolves to from inside the function body being lowered,
    /// for callers that have a name and not the reference -- a callee path,
    /// a string `ref`. The body's lexical scope chain, up to its module;
    /// stops at the first declaration of the name, classified or not --
    /// except that a prop bound at the call site to a *name* is that name,
    /// resolved where it was written: `<Field onSave={setDraft} />` makes
    /// `onSave` the setter of `storage.draft` inside `Field`, and
    /// `<Field setDraft={setDraft} />` the same, rather than the parameter
    /// that shadows the caller's binding. A component body sees nothing
    /// else of its caller's (a name it does not declare and is not passed
    /// is a `ReferenceError` in React, whatever the caller declares).
    /// A render callback's parameter in sight shadows every declaration of
    /// its name outside the callback (round 3 #12).
    pub(super) fn binding_named(&self, name: &str) -> Option<&Binding<'a>> {
        if lookup(&self.scope.frames, self.scope.view, name)
            .is_some_and(|(_, bound, _)| matches!(bound.value, BoundValue::Local))
        {
            return None;
        }
        self.binding_named_within(name, self.scope.view.body).map(|(_, binding)| binding)
    }

    /// [`Self::binding_named`] from `body` -- the body an expression was
    /// written in, which for one substituted from a prop or constant is the
    /// one its view names (the expression lowerer's [`Resolve`] asks this
    /// way) -- with the body the name resolved through. The walk crosses a
    /// call only through a prop, never through the stack: markup a route
    /// passes into a component resolves in the route's body because its
    /// view says so, not because the component's body is beneath it.
    /// Finds the live `BodyId` along the sight chain starting at `start_id`
    /// that owns a symbol declared in `sym_scope` of `module_id`.
    fn lexical_owner_body(
        &self,
        start_id: BodyId,
        module_id: ModuleId,
        sym_scope: ScopeId,
    ) -> BodyId {
        let scoping = &self.graph.modules[module_id.index()].scoping;
        if sym_scope == scoping.root_scope_id() {
            return start_id;
        }
        let mut cur = Some(start_id);
        while let Some(bid) = cur {
            let b = &self.scope.bodies[bid.index()];
            if b.module == module_id
                && (b.scope == sym_scope
                    || scoping
                        .scope_ancestors(sym_scope)
                        .any(|anc| anc == b.scope && anc != scoping.root_scope_id()))
            {
                return bid;
            }
            cur = next_body_in_sight(b);
        }
        start_id
    }

    pub(super) fn binding_named_within(
        &self,
        name: &str,
        body: Option<BodyId>,
    ) -> Option<(BodyId, &Binding<'a>)> {
        let mut cursor = body;
        while let Some(id) = cursor {
            let body = &self.scope.bodies[id.index()];
            let module = &self.graph.modules[body.module.index()];
            if let Some(symbol) = module.scoping.find_binding(body.scope, name.into()) {
                if module.import_targets.contains_key(&symbol) {
                    let (target_mod, target_sym) = self.canonical_symbol((body.module, symbol));
                    let target_module = &self.graph.modules[target_mod.index()];
                    if let Some(target_binding @ Binding::ModuleValue { .. }) =
                        target_module.symbols.get(target_sym)
                    {
                        return Some((target_module.root_body, target_binding));
                    }
                }
                let owner_id = self.lexical_owner_body(
                    id,
                    body.module,
                    module.scoping.symbol_scope_id(symbol),
                );
                let binding = self
                    .scope
                    .instance_state
                    .get(&(owner_id, symbol))
                    .or_else(|| module.symbols.get(symbol));
                if matches!(binding, Some(Binding::Prop)) {
                    if let Some(Bound { value: BoundValue::Expression(passed), view }) =
                        self.passed_prop(name, owner_id)
                    {
                        if let Expression::Identifier(passed) = passed.without_parentheses() {
                            return self.binding_named_within(passed.name.as_str(), view.body);
                        }
                    }
                }
                return binding.map(|binding| (owner_id, binding));
            }
            cursor = next_body_in_sight(body);
        }
        None
    }

    /// The value the prop `name` of the component whose body is `body` was
    /// bound to at its call site, if it was passed there rather than
    /// defaulted, with the view it was written in.
    fn passed_prop(&self, name: &str, body: BodyId) -> Option<Bound<'a>> {
        let params = self.scope.bodies[body.index()].params?;
        self.scope.frames[params.index()].passed(name)
    }

    /// The declaration `name` resolves to from `body`, as
    /// [`Self::binding_named_within`] finds it but before classification:
    /// the module and symbol, and the body the name resolved through.
    pub(super) fn declaration_named(
        &self,
        name: &str,
        body: Option<BodyId>,
    ) -> Option<(ModuleId, SymbolId, BodyId)> {
        let mut cursor = body;
        while let Some(id) = cursor {
            let body = &self.scope.bodies[id.index()];
            let scoping = &self.graph.modules[body.module.index()].scoping;
            if let Some(symbol) = scoping.find_binding(body.scope, name.into()) {
                let owner_id =
                    self.lexical_owner_body(id, body.module, scoping.symbol_scope_id(symbol));
                return Some((body.module, symbol, owner_id));
            }
            cursor = next_body_in_sight(body);
        }
        None
    }

    /// Resolves `expr` (`ns` or `ns.sub`) to a `ModuleId` when it names an
    /// imported module namespace in `body`.
    pub(super) fn resolve_expr_namespace(
        &self,
        expr: &Expression<'a>,
        body: Option<BodyId>,
    ) -> Option<ModuleId> {
        match expr.get_inner_expression() {
            Expression::Identifier(ident) => {
                match self.binding_named_within(ident.name.as_str(), body) {
                    Some((_, Binding::ModuleNamespace { module, .. })) => Some(*module),
                    _ => None,
                }
            }
            Expression::StaticMemberExpression(mem) => {
                let parent_ns = self.resolve_expr_namespace(&mem.object, body)?;
                self.graph.modules[parent_ns.index()]
                    .exported_namespaces
                    .get(mem.property.name.as_str())
                    .copied()
            }
            _ => None,
        }
    }

    /// If `mem` is `ns.PROP` (or `ns.sub.PROP`) and `PROP` is an exported
    /// module value with an initializer in that module, returns
    /// `(decl_module_root_body, init_expr)`.
    pub(super) fn resolve_namespace_value_init(
        &self,
        mem: &StaticMemberExpression<'a>,
        body: Option<BodyId>,
    ) -> Option<(BodyId, &'a Expression<'a>)> {
        let ns_mod = self.resolve_expr_namespace(&mem.object, body)?;
        let prop = mem.property.name.as_str();
        let target_mod = &self.graph.modules[ns_mod.index()];
        let &target_key = target_mod.export_targets.get(prop)?;
        let (decl_mod, sym) = self.canonical_symbol(target_key);
        let decl_module = &self.graph.modules[decl_mod.index()];
        match decl_module.symbols.get(sym)? {
            Binding::ModuleValue { init: Some(init) } => Some((decl_module.root_body, *init)),
            _ => None,
        }
    }

    /// The store key the state value `name` reads.
    pub(super) fn state_key_named(&self, name: &str) -> Option<&str> {
        match self.binding_named(name)? {
            Binding::StateValue { key } => Some(key),
            _ => None,
        }
    }

    /// The store key the setter `name` writes.
    pub(super) fn setter_key_named(&self, name: &str) -> Option<&str> {
        match self.binding_named(name)? {
            Binding::StateSetter { key } => Some(key),
            _ => None,
        }
    }

    /// CEL expression reading a state key whose value is not simply the key:
    /// a repeater-scoped one (`map[String(key)] ?? default`), or one an
    /// instance initializes when its lifecycle scope mounts (`key ?? init`),
    /// stripping any handler snapshot prefix (`__ae_snap_`) when looking up
    /// its spec.
    pub(super) fn repeater_state_read(&self, state_key: &str) -> Option<ProtoExpr> {
        let base_key = state_key.strip_prefix("__ae_snap_").unwrap_or(state_key);
        if let Some(init) = self.state.mount_defaults.get(base_key) {
            return Some(crate::expr::lower::cel_binary(
                "??",
                crate::expr::lower::ident_expr(state_key),
                init.clone(),
            ));
        }
        let spec = self.state.repeater_scoped.get(base_key)?;
        let indexed = crate::expr::lower::cel_binary(
            "_[_]",
            crate::expr::lower::ident_expr(state_key),
            spec.row_key_cel.clone(),
        );
        Some(crate::expr::lower::cel_binary("??", indexed, spec.default_cel.clone()))
    }

    /// Whether `name` is bound by `useRouter()` or `useNavigate()`.
    pub(super) fn is_router_named(&self, name: &str) -> bool {
        matches!(self.binding_named(name), Some(Binding::Router(_)))
    }

    /// Whether `name` is bound to the `i18n` handle (`useTranslation()` or
    /// `import i18n from 'i18next'`).
    pub(super) fn is_i18n_named(&self, name: &str) -> bool {
        matches!(self.binding_named(name), Some(Binding::I18n))
    }

    /// The `AuthParams.Op` `name` is bound to via `useAuth()`, if any.
    pub(super) fn auth_action_named(
        &self,
        name: &str,
    ) -> Option<layout_rust_proto::auth_params::Op> {
        match self.binding_named(name) {
            Some(Binding::AuthAction(op)) => Some(*op),
            _ => None,
        }
    }

    /// Whether `name` is bound to the whole `useAuth()` handle (`StateValue { key: "sys.auth" }`).
    pub(super) fn is_auth_handle_named(&self, name: &str) -> bool {
        matches!(self.binding_named(name), Some(Binding::StateValue { key }) if key == "sys.auth")
    }

    /// The `NotificationsParams.Op` `name` is bound to via `useNotifications()`, if any.
    pub(super) fn notifications_action_named(
        &self,
        name: &str,
    ) -> Option<layout_rust_proto::notifications_params::Op> {
        match self.binding_named(name) {
            Some(Binding::NotificationsAction(op)) => Some(*op),
            _ => None,
        }
    }

    /// Whether `name` is bound to the whole `useNotifications()` handle (`StateValue { key:
    /// "sys.notifications" }`).
    pub(super) fn is_notifications_handle_named(&self, name: &str) -> bool {
        matches!(
            self.binding_named(name),
            Some(Binding::StateValue { key }) if key == "sys.notifications"
        )
    }

    /// The node the ref, media or dialog handle `name` is attached to, once
    /// it is: a ref before its `ref={..}` has no node yet.
    pub(super) fn attached_node_named(&self, name: &str) -> Option<&str> {
        match self.binding_named(name)? {
            Binding::Ref { target } | Binding::Media { target } | Binding::Dialog { target }
                if !target.is_empty() =>
            {
                Some(target)
            }
            _ => None,
        }
    }

    /// Records that the ref named by `ident` -- or, for a string ref, by
    /// `name` -- is attached to node `target`. The name resolves as a
    /// reference in the current module first, then as
    /// [`Self::binding_named`] does; whatever it names becomes the ref. A
    /// prop that carries a ref is the ref inside the component *and* is
    /// followed to the name it was bound to at the call site, so the
    /// caller's `useRef` is attached too and the caller's `Aether.focus(box)`
    /// reaches the node inside the component (plan item 3.4).
    pub(super) fn classify_ref_target(
        &mut self,
        ident: Option<&IdentifierReference<'_>>,
        name: &str,
        target: String,
    ) {
        let mut found = match ident.and_then(|ident| self.symbol_of(ident)) {
            Some(symbol) => Some((self.walk.module, symbol, self.scope.view.body)),
            None => self
                .declaration_named(name, self.scope.view.body)
                .map(|(module, symbol, body)| (module, symbol, Some(body))),
        };
        let mut name = name.to_owned();
        // Bounded like `frames::follow`: a prop chain is as long as the
        // inlining path, never a cycle, but the bound costs nothing.
        for _ in 0..64 {
            let Some((module, symbol, body)) = found else {
                return;
            };
            let was_prop = matches!(
                self.graph.modules[module.index()].symbols.get(symbol),
                Some(Binding::Prop)
            );
            self.graph.modules[module.index()]
                .symbols
                .set(symbol, Binding::Ref { target: target.clone() });
            let mut alias_cur = (module, symbol);
            for _ in 0..16 {
                let Some(&inner) = self.scope.aliased_refs.get(&alias_cur) else {
                    break;
                };
                self.graph.modules[inner.0.index()]
                    .symbols
                    .set(inner.1, Binding::Ref { target: target.clone() });
                alias_cur = inner;
            }
            let Some(body) = body.filter(|_| was_prop) else {
                return;
            };
            let Some(Bound { value: BoundValue::Expression(passed), view }) =
                self.passed_prop(&name, body)
            else {
                return;
            };
            let Expression::Identifier(passed) = passed.without_parentheses() else {
                return;
            };
            name = passed.name.to_string();
            found = self
                .declaration_named(&name, view.body)
                .map(|(module, symbol, body)| (module, symbol, Some(body)));
        }
    }

    /// Every classified binding of the graph with the name it is declared
    /// under, module by module in declaration order: what the module
    /// assembly binds once per name (`script.rs`, `module_script`) and the
    /// fold's setter hint reads (`script/fold.rs`, `setter_for`). Two
    /// declarations of one name -- a hook alias in two components -- are two
    /// entries; a reader that keys by name keeps the later one, as the name
    /// maps this replaced did.
    pub(super) fn bindings_named(&self) -> impl Iterator<Item = (&str, &Binding<'a>)> {
        self.graph.modules.iter().flat_map(|module| {
            module
                .symbols
                .iter()
                .map(move |(symbol, binding)| (module.scoping.symbol_name(symbol), binding))
        })
    }

    /// [`Self::bindings_named`] without the `useState`-family names of
    /// inlined components: each instance of one has a key of its own, so
    /// no one module-wide `const setOpen` can stand for all of them, and
    /// two components' `setOpen`s no longer fight over one name. The fold
    /// spells such a setter where it is used instead (`script/fold.rs`,
    /// `resolve_identifier`).
    pub(super) fn module_bindings_named(&self) -> impl Iterator<Item = (&str, &Binding<'a>)> {
        self.graph.modules.iter().enumerate().flat_map(move |(index, module)| {
            let per_instance = move |symbol: SymbolId| {
                self.scope.instance_symbols.iter().any(|&(m, s)| m.index() == index && s == symbol)
            };
            module
                .symbols
                .iter()
                .filter(move |&(symbol, _)| !per_instance(symbol))
                .map(move |(symbol, binding)| (module.scoping.symbol_name(symbol), binding))
        })
    }

    /// Re-points every ref attached to node `previous` at `target`: the
    /// element's `ref` was read before its author-supplied `id`.
    pub(super) fn repoint_refs(&mut self, previous: &str, target: &str) {
        for module in &mut self.graph.modules {
            for binding in module.symbols.iter_mut() {
                if let Binding::Ref { target: attached } = binding {
                    if attached == previous {
                        *attached = target.to_owned();
                    }
                }
            }
        }
    }

    /// For the tests: every module of the graph, in order, with its path and
    /// its classified bindings as `"name: binding"`, sorted.
    #[cfg(test)]
    pub(super) fn symbol_censuses(&self) -> Vec<(String, Vec<String>)> {
        self.graph
            .modules
            .iter()
            .map(|module| {
                let mut census: Vec<String> = module
                    .symbols
                    .iter()
                    .map(|(symbol, binding)| {
                        format!("{}: {:?}", module.scoping.symbol_name(symbol), binding)
                    })
                    .collect();
                census.sort();
                (module.path.display().to_string(), census)
            })
            .collect()
    }
}

impl Resolve for Lowerer<'_> {
    /// What the expression lowerer asks of a name that none of its own
    /// scopes bind, answered by [`Self::binding_named_within`] from the
    /// body the expression was written in: a state value, a module constant
    /// with an initializer (whose own names resolve with no frames, from the
    /// body that found it -- its module's), or a component (declared, an
    /// expression, or imported); anything else -- a helper, a ref, a prop
    /// the frames did not have, an unclassified local -- lowers as itself.
    fn resolve(&self, name: &str, body: Option<BodyId>) -> Named<'_> {
        match self.binding_named_within(name, body) {
            Some((_, Binding::StateValue { key })) => {
                match self.walk.snapshots.iter().find(|(written, _)| written == key) {
                    Some((_, snapshot)) => Named::State(snapshot),
                    None => Named::State(key),
                }
            }
            Some((body, Binding::ModuleValue { init: Some(init) })) => {
                Named::ModuleValue { init: *init, view: View { frame: None, body: Some(body) } }
            }
            Some((_, binding @ Binding::ModuleValue { init: None })) => {
                self.load_time_value(binding).unwrap_or(Named::Unknown)
            }
            Some((_, Binding::ModuleNamespace { module, .. })) => Named::ModuleNamespace(module.0),
            Some((_, Binding::Component { .. } | Binding::ComponentExpr)) => Named::Component,
            Some((_, Binding::I18n)) => Named::I18n,
            Some((_, Binding::I18nReady)) => Named::I18nReady,
            Some((_, Binding::I18nT(scope))) => Named::I18nT(scope),
            _ => Named::Unknown,
        }
    }

    fn resolve_namespace_member(&self, module: u32, prop: &str) -> Named<'_> {
        let Some(module) = self.graph.modules.get(module as usize) else {
            return Named::Unknown;
        };
        if let Some(&ns_mod) = module.exported_namespaces.get(prop) {
            return Named::ModuleNamespace(ns_mod.0);
        }
        if let Some(&target_key) = module.export_targets.get(prop) {
            let (target_mod, target_sym) = self.canonical_symbol(target_key);
            let target_module = &self.graph.modules[target_mod.index()];
            match target_module.symbols.get(target_sym) {
                Some(Binding::ModuleValue { init: Some(init) }) => {
                    return Named::ModuleValue {
                        init: *init,
                        view: View { frame: None, body: Some(target_module.root_body) },
                    };
                }
                Some(binding @ Binding::ModuleValue { init: None }) => {
                    return self.load_time_value(binding).unwrap_or(Named::Unknown);
                }
                Some(Binding::Component { .. } | Binding::ComponentExpr) => {
                    return Named::Component;
                }
                Some(Binding::ModuleNamespace { module: ns_mod, .. }) => {
                    return Named::ModuleNamespace(ns_mod.0);
                }
                _ => {}
            }
        }
        Named::Unknown
    }

    fn record_i18n_key(&self, key: &str, default_value: Option<&str>, ordinal: bool, span: Span) {
        self.record_i18n_key_entry(key, default_value, ordinal, span);
    }

    fn record_i18n_prefix(&self, prefix: &str, span: Span) {
        self.record_i18n_prefix_entries(prefix, span);
    }

    fn i18n_key_exists(&self, key: &str, scope: &I18nScope) -> bool {
        self.check_i18n_key_exists(key, scope)
    }

    fn is_clsx_import(&self, name: &str, body: Option<BodyId>) -> bool {
        matches!(
            self.binding_named_within(name, body),
            Some((_, Binding::Import { source }))
                if matches!(source.as_str(), "clsx" | "clsx/lite" | "classnames")
        )
    }

    fn emit_i18n_error(&self, message: String, explanation: &str, fix: Option<&str>, span: Span) {
        self.push_i18n_diagnostic(
            DiagnosticSeverity::Error,
            DiagnosticCode::UnsupportedJsxApi,
            message,
            explanation,
            fix,
            span,
        );
    }

    fn note_helper_inlined(&self, called_as: &str, declared_as: &str, home: Option<BodyId>) {
        let mut inlined = self.audit.inlined_helpers.borrow_mut();
        // The declaration itself, under the name it claims in the script
        // module (`fmt$1` when another declaration took `fmt`): the names
        // AE2102 reports by. A bare spelling would also hide an unrelated
        // helper of the same name in another module.
        if let Some((module, symbol, _)) = self.declaration_named(declared_as, home) {
            let claimed = self.helpers.emitted.get(&(module, symbol));
            inlined.insert(claimed.map_or_else(|| declared_as.to_owned(), String::clone));
            return;
        }
        inlined.insert(called_as.to_string());
        inlined.insert(declared_as.to_string());
    }

    fn helper(&self, name: &str, body: Option<BodyId>) -> Option<ResolvedHelper<'_>> {
        let (found_in, binding) = self.binding_named_within(name, body)?;
        let Binding::Helper = binding else {
            return None;
        };
        let body = &self.scope.bodies[found_in.index()];
        let module_id = body.module;
        let module = &self.graph.modules[module_id.index()];
        let symbol = module.scoping.find_binding(body.scope, name.into())?;
        if module.scoping.symbol_scope_id(symbol) != module.scoping.root_scope_id() {
            if module_id != self.walk.module {
                return None;
            }
            let (def, span) =
                self.helpers.statements.iter().rev().find_map(|&(mod_id, stmt)| {
                    if mod_id != module_id {
                        return None;
                    }
                    stmt_to_helper_def(stmt, name, symbol)
                })?;
            let defining_view = self.defining_view(self.scope.view, found_in);
            if !self.body_helper_reads_only_reachable(
                module_id,
                span,
                &def,
                body.scope,
                defining_view,
            ) {
                return None;
            }
            return Some(ResolvedHelper { def, view: defining_view, foreign: false });
        }
        if let Some(ImportedName { kind: ImportKind::Component { func, module: home }, .. }) =
            module.imports.get(name)
        {
            let declared_name = func.id.as_ref().map_or("default_export", |id| id.name.as_str());
            let def = HelperDef::of_function(declared_name, func)?;
            if !self.helper_reads_only_reachable(*home, func.span, &def, None) {
                return None;
            }
            let home_body = self.graph.modules[home.index()].root_body;
            return Some(ResolvedHelper {
                def,
                view: View { frame: None, body: Some(home_body) },
                foreign: *home != self.walk.module,
            });
        }
        let (def, span) = match module.functions.declared.get(name) {
            Some(func) => {
                (HelperDef::of_function(func.id.as_ref()?.name.as_str(), func)?, func.span)
            }
            None => {
                let (declared_name, init) = top_level_function_initializer(module.program, name)?;
                (HelperDef::of_initializer(declared_name, init)?, init.span())
            }
        };
        if !self.helper_reads_only_reachable(module_id, span, &def, Some(body.scope)) {
            return None;
        }
        Some(ResolvedHelper {
            def,
            view: View { frame: None, body: Some(found_in) },
            foreign: module_id != self.walk.module,
        })
    }

    fn namespace_helper(&self, module: u32, prop: &str) -> Option<ResolvedHelper<'_>> {
        let module = self.graph.modules.get(module as usize)?;
        let (&exported_key, &(func, home)) = module.exported_callables.get_key_value(prop)?;
        if let Some(sym) = declared_symbol(func) {
            if matches!(
                self.graph.modules[home.index()].symbols.get(sym),
                Some(Binding::Component { .. } | Binding::ComponentExpr)
            ) {
                return None;
            }
        }
        let declared_name = func.id.as_ref().map_or(exported_key, |id| id.name.as_str());
        let def = HelperDef::of_function(declared_name, func)?;
        if !self.helper_reads_only_reachable(home, func.span, &def, None) {
            return None;
        }
        let home_body = self.graph.modules[home.index()].root_body;
        Some(ResolvedHelper {
            def,
            view: View { frame: None, body: Some(home_body) },
            foreign: home != self.walk.module,
        })
    }

    fn check_helper_def(
        &self,
        body: Option<BodyId>,
        span: Span,
        def: &HelperDef<'_>,
    ) -> Option<(View, bool)> {
        let body_id = body?;
        let body_entry = &self.scope.bodies[body_id.index()];
        let module_id = body_entry.module;
        let root_scope = self.graph.modules[module_id.index()].scoping.root_scope_id();
        if body_entry.scope != root_scope {
            if module_id != self.walk.module {
                return None;
            }
            let defining_view = self.defining_view(self.scope.view, body_id);
            if !self.body_helper_reads_only_reachable(
                module_id,
                span,
                def,
                body_entry.scope,
                defining_view,
            ) {
                return None;
            }
            return Some((defining_view, false));
        }
        if !self.helper_reads_only_reachable(module_id, span, def, Some(body_entry.scope)) {
            return None;
        }
        Some((View { frame: None, body: Some(body_id) }, module_id != self.walk.module))
    }

    fn input_validity_cel(&self) -> Option<ProtoExpr> {
        self.walk.input_validity.as_ref().map(|e| e.to_owned())
    }

    fn repeater_state_read(&self, state_key: &str) -> Option<ProtoExpr> {
        Lowerer::repeater_state_read(self, state_key)
    }

    fn handler_cel_local(&self, name: &str) -> Option<ProtoExpr> {
        if name.starts_with("__ae_derived_cel_") {
            if let Some((_, snap)) = self.walk.snapshots.iter().find(|(written, _)| written == name)
            {
                return Some(crate::expr::lower::ident_expr(snap));
            }
        }
        self.walk
            .handler_cel_locals
            .iter()
            .rev()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.to_owned())
    }

    fn type_fields(&self, type_name: &str) -> Option<Vec<String>> {
        let module = &self.graph.modules[self.walk.module.index()];
        for stmt in &module.program.body {
            let inner = match stmt {
                Statement::ExportDeclaration(exp) => &exp.declaration,
                _ => match stmt.as_declaration() {
                    Some(decl) => decl,
                    None => continue,
                },
            };
            match inner {
                // An inherited member is not in the body.
                Declaration::TSInterfaceDeclaration(iface) if iface.id.name == type_name => {
                    return if iface.extends.is_empty() {
                        crate::expr::lower::ts_signature_fields(&iface.body.body)
                    } else {
                        None
                    };
                }
                Declaration::TSTypeAliasDeclaration(alias) if alias.id.name == type_name => {
                    return match &alias.type_annotation {
                        oxc_ast::ast::TSType::TSTypeLiteral(lit) => {
                            crate::expr::lower::ts_signature_fields(&lit.members)
                        }
                        _ => None,
                    };
                }
                _ => {}
            }
        }
        None
    }

    /// The fields of the state `key`'s initial value: an object's keys, or
    /// the keys of an array's elements when every element is an object with
    /// the same keys.
    fn state_object_fields(&self, key: &str) -> Option<Vec<String>> {
        let clean = key.strip_prefix("state.").unwrap_or(key);
        let val = self.state.initial.get(clean).or_else(|| self.state.initial.get(key))?;
        let fields = match val {
            serde_json::Value::Object(map) => map.keys().cloned().collect(),
            serde_json::Value::Array(arr) => {
                let mut objects = arr.iter().map(|el| el.as_object());
                let first: Vec<String> = objects.next()??.keys().cloned().collect();
                for object in objects {
                    let object = object?;
                    if object.len() != first.len() || !first.iter().all(|k| object.contains_key(k))
                    {
                        return None;
                    }
                }
                first
            }
            _ => return None,
        };
        (!fields.is_empty()).then_some(fields)
    }

    fn state_primitive_kind(&self, key: &str) -> Option<crate::expr::vocab::Kind> {
        use crate::expr::vocab::Kind;
        let clean = key.strip_prefix("state.").unwrap_or(key);
        if matches!(clean, "sys.theme" | "sys.locale" | "sys.platform" | "sys.colorScheme") {
            return Some(Kind::String);
        }
        if clean.starts_with("sys.media.") || clean.starts_with("sys.experiments.") {
            return Some(Kind::Bool);
        }
        if clean.starts_with("sys.window.") || clean.starts_with("sys.safeArea.") {
            return Some(Kind::Number);
        }
        if let Some(spec) = self.state.repeater_scoped.get(clean) {
            if spec.default_cel.has_const_expr() {
                let c = spec.default_cel.const_expr();
                if c.has_int64_value() || c.has_double_value() || c.has_uint64_value() {
                    return Some(Kind::Number);
                }
                if c.has_string_value() {
                    return Some(Kind::String);
                }
                if c.has_bool_value() {
                    return Some(Kind::Bool);
                }
            }
        }
        let val = self.state.initial.get(clean).or_else(|| self.state.initial.get(key))?;
        match val {
            serde_json::Value::Number(_) => Some(Kind::Number),
            serde_json::Value::String(_) => Some(Kind::String),
            serde_json::Value::Bool(_) => Some(Kind::Bool),
            _ => None,
        }
    }

    fn state_member_primitive_kind(
        &self,
        key: &str,
        path: &[&str],
    ) -> Option<crate::expr::vocab::Kind> {
        if path.is_empty() {
            return None;
        }
        let clean = key.strip_prefix("state.").unwrap_or(key);
        let mut cur = self.state.initial.get(clean).or_else(|| self.state.initial.get(key))?;
        if !cur.is_object() {
            return None;
        }
        for seg in path {
            cur = cur.as_object()?.get(*seg)?;
        }
        json_val_primitive_kind(cur)
    }

    fn state_array_elem_field_kinds(&self, key: &str) -> Vec<(String, crate::expr::vocab::Kind)> {
        let clean = key.strip_prefix("state.").unwrap_or(key);
        let Some(serde_json::Value::Array(arr)) =
            self.state.initial.get(clean).or_else(|| self.state.initial.get(key))
        else {
            return Vec::new();
        };
        let Some(first) = arr.first() else {
            return Vec::new();
        };
        let mut candidates = Vec::new();
        collect_json_object_prim_paths(first, "", 0, &mut candidates);
        if candidates.is_empty() {
            return Vec::new();
        }
        for elem in &arr[1..] {
            candidates.retain(|(path, kind)| {
                let mut cur = elem;
                for seg in path.split('.') {
                    let Some(next) = cur.as_object().and_then(|o| o.get(seg)) else {
                        return false;
                    };
                    cur = next;
                }
                json_val_primitive_kind(cur) == Some(*kind)
            });
            if candidates.is_empty() {
                break;
            }
        }
        candidates
    }

    fn repeater_member_primitive_kind(
        &self,
        ident: &str,
        path: &[&str],
    ) -> Option<crate::expr::vocab::Kind> {
        use crate::expr::vocab::Kind;
        for scope in self.walk.repeater_items.iter().rev() {
            if path.is_empty() && !scope.index_var.is_empty() && ident == scope.index_var {
                return Some(Kind::Number);
            }
            if !path.is_empty() && ident == scope.item_var {
                let joined = path.join(".");
                return self
                    .state_array_elem_field_kinds(&scope.items_state_key)
                    .into_iter()
                    .find_map(|(p, k)| (p == joined).then_some(k));
            }
        }
        None
    }
}

fn json_val_primitive_kind(val: &serde_json::Value) -> Option<crate::expr::vocab::Kind> {
    use crate::expr::vocab::Kind;
    match val {
        serde_json::Value::Number(_) => Some(Kind::Number),
        serde_json::Value::String(_) => Some(Kind::String),
        serde_json::Value::Bool(_) => Some(Kind::Bool),
        _ => None,
    }
}

fn collect_json_object_prim_paths(
    val: &serde_json::Value,
    prefix: &str,
    depth: usize,
    out: &mut Vec<(String, crate::expr::vocab::Kind)>,
) {
    if depth >= 4 {
        return;
    }
    let Some(obj) = val.as_object() else {
        return;
    };
    for (k, v) in obj {
        let full = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
        if let Some(kind) = json_val_primitive_kind(v) {
            out.push((full, kind));
        } else if v.is_object() {
            collect_json_object_prim_paths(v, &full, depth + 1, out);
        }
    }
}

impl<'a> Lowerer<'a> {
    /// Whether every name the helper `def` of module `module`, declared at
    /// `span`, reads resolves once it is inlined into a binding: its own
    /// parameters and constants, a global, a module constant, another
    /// module-level helper, or an imported constant/helper/namespace.
    fn helper_reads_only_reachable(
        &self,
        module: ModuleId,
        span: Span,
        def: &HelperDef<'_>,
        lookup: Option<ScopeId>,
    ) -> bool {
        use oxc_ast_visit::Visit as _;
        let mut refs = ReferenceCollector::default();
        for param in &def.params.items {
            refs.visit_formal_parameter(param);
        }
        match def.body {
            crate::expr::lower::HelperBody::Expr(expr) => refs.visit_expression(expr),
            crate::expr::lower::HelperBody::Stmts(stmts) => {
                for stmt in stmts {
                    refs.visit_statement(stmt);
                }
            }
        }
        let mut pending: Vec<(ModuleId, String, oxc_syntax::reference::ReferenceId)> =
            refs.found.into_iter().map(|(name, r)| (module, name.to_string(), r)).collect();
        let mut visited: HashSet<(ModuleId, SymbolId)> = HashSet::new();
        let mut depth = 0;
        while !pending.is_empty() {
            depth += 1;
            if depth > 8 {
                return false;
            }
            let mut next = Vec::new();
            for (cur_mod, ref_name, reference) in pending {
                let table = &self.graph.modules[cur_mod.index()];
                let scoping = &table.scoping;
                let ref_info = scoping.get_reference(reference);
                if !ref_info.is_value() {
                    continue;
                }
                let Some(symbol) = ref_info.symbol_id() else {
                    continue;
                };
                if cur_mod == module {
                    let declared = scoping.symbol_span(symbol);
                    if declared.start >= span.start && declared.end <= span.end {
                        continue;
                    }
                }
                if scoping.symbol_scope_id(symbol) != scoping.root_scope_id() {
                    return false;
                }
                if cur_mod == module {
                    if let Some(scope) = lookup {
                        if scoping.find_binding(scope, ref_name.as_str().into()) != Some(symbol) {
                            return false;
                        }
                    }
                }
                let (target_mod, target_sym) = self.canonical_symbol((cur_mod, symbol));
                if !visited.insert((target_mod, target_sym)) {
                    continue;
                }
                let target_table = &self.graph.modules[target_mod.index()];
                match target_table.symbols.get(target_sym) {
                    Some(Binding::ModuleValue { init: Some(init) }) => {
                        let mut inner = ReferenceCollector::default();
                        inner.visit_expression(init);
                        for (inner_name, inner_ref) in inner.found {
                            next.push((target_mod, inner_name.to_string(), inner_ref));
                        }
                    }
                    Some(
                        Binding::Helper
                        | Binding::Component { .. }
                        | Binding::ModuleNamespace { .. }
                        | Binding::I18n
                        | Binding::I18nReady
                        | Binding::I18nT(_),
                    ) => {}
                    _ => return false,
                }
            }
            pending = next;
        }
        true
    }

    /// Checks whether a component-body value-returning helper only reads
    /// bindings that are reachable when inlined (state values, body constants,
    /// other pure helpers, module constants, components, module namespaces,
    /// and i18n bindings), without closing over component props, refs, or
    /// setters.
    fn body_helper_reads_only_reachable(
        &self,
        module: ModuleId,
        span: Span,
        def: &HelperDef<'_>,
        body_scope: ScopeId,
        defining_view: View,
    ) -> bool {
        use oxc_ast_visit::Visit as _;
        let mut refs = ReferenceCollector::default();
        for param in &def.params.items {
            refs.visit_formal_parameter(param);
        }
        match def.body {
            crate::expr::lower::HelperBody::Expr(expr) => refs.visit_expression(expr),
            crate::expr::lower::HelperBody::Stmts(stmts) => {
                for stmt in stmts {
                    refs.visit_statement(stmt);
                }
            }
        }
        let mut pending: Vec<(
            ModuleId,
            Option<ScopeId>,
            Option<Span>,
            View,
            String,
            oxc_syntax::reference::ReferenceId,
        )> = refs
            .found
            .into_iter()
            .map(|(name, r)| {
                (module, Some(body_scope), Some(span), defining_view, name.to_string(), r)
            })
            .collect();
        let mut visited: HashSet<(ModuleId, SymbolId)> = HashSet::new();
        let mut depth = 0;
        while !pending.is_empty() {
            depth += 1;
            if depth > 8 {
                return false;
            }
            let mut next = Vec::new();
            for (cur_mod, cur_scope, local_span, cur_view, ref_name, reference) in pending {
                if lookup(&self.scope.frames, cur_view, &ref_name)
                    .is_some_and(|(_, b, _)| matches!(b.value, BoundValue::Local))
                {
                    continue;
                }
                let table = &self.graph.modules[cur_mod.index()];
                let scoping = &table.scoping;
                let ref_info = scoping.get_reference(reference);
                if !ref_info.is_value() {
                    continue;
                }
                let Some(symbol) = ref_info.symbol_id() else {
                    continue;
                };
                if let Some(span) = local_span {
                    let declared = scoping.symbol_span(symbol);
                    if declared.start >= span.start && declared.end <= span.end {
                        continue;
                    }
                }
                if let Some(scope_to_check) = cur_scope {
                    if scoping.find_binding(scope_to_check, ref_name.as_str().into())
                        != Some(symbol)
                    {
                        return false;
                    }
                }
                let (target_mod, target_sym) = self.canonical_symbol((cur_mod, symbol));
                if !visited.insert((target_mod, target_sym)) {
                    continue;
                }
                let target_table = &self.graph.modules[target_mod.index()];
                let resolved_binding = self
                    .instance_binding_in_view(target_mod, target_sym, cur_view.body)
                    .or_else(|| target_table.symbols.get(target_sym));
                match resolved_binding {
                    Some(Binding::ModuleValue { init: Some(init) }) => {
                        let mut inner = ReferenceCollector::default();
                        inner.visit_expression(init);
                        let mod_view = View { frame: None, body: Some(target_table.root_body) };
                        for (inner_name, inner_ref) in inner.found {
                            next.push((
                                target_mod,
                                None,
                                None,
                                mod_view,
                                inner_name.to_string(),
                                inner_ref,
                            ));
                        }
                    }
                    Some(Binding::BodyConst) | Some(Binding::Prop)
                        if !matches!(resolved_binding, Some(Binding::Prop))
                            || !self.walk.in_command_lowering =>
                    {
                        match self.bound_in(&ref_name, cur_view) {
                            Some(Bound {
                                value:
                                    BoundValue::String(_)
                                    | BoundValue::Number(_)
                                    | BoundValue::Bool(_)
                                    | BoundValue::Null
                                    | BoundValue::Local,
                                ..
                            }) => {}
                            Some(Bound {
                                value: BoundValue::Expression(init),
                                view: init_view,
                            }) => {
                                let Some(init_body_id) = init_view.body else {
                                    return false;
                                };
                                let init_body = &self.scope.bodies[init_body_id.index()];
                                let init_mod = init_body.module;
                                let init_scope = (init_body.scope
                                    != self.graph.modules[init_mod.index()]
                                        .scoping
                                        .root_scope_id())
                                .then_some(init_body.scope);
                                let mut inner = ReferenceCollector::default();
                                inner.visit_expression(init);
                                for (inner_name, inner_ref) in inner.found {
                                    next.push((
                                        init_mod,
                                        init_scope,
                                        Some(init.span()),
                                        init_view,
                                        inner_name.to_string(),
                                        inner_ref,
                                    ));
                                }
                            }
                            _ => return false,
                        }
                    }
                    Some(Binding::Helper) => {
                        if target_mod == module
                            && target_table.scoping.symbol_scope_id(target_sym)
                                != target_table.scoping.root_scope_id()
                        {
                            let Some((inner_def, inner_span)) =
                                self.helpers.statements.iter().rev().find_map(|&(mod_id, stmt)| {
                                    if mod_id != target_mod {
                                        return None;
                                    }
                                    stmt_to_helper_def(stmt, &ref_name, target_sym)
                                })
                            else {
                                return false;
                            };
                            let mut inner = ReferenceCollector::default();
                            for param in &inner_def.params.items {
                                inner.visit_formal_parameter(param);
                            }
                            match inner_def.body {
                                crate::expr::lower::HelperBody::Expr(expr) => {
                                    inner.visit_expression(expr)
                                }
                                crate::expr::lower::HelperBody::Stmts(stmts) => {
                                    for stmt in stmts {
                                        inner.visit_statement(stmt);
                                    }
                                }
                            }
                            for (inner_name, inner_ref) in inner.found {
                                next.push((
                                    target_mod,
                                    Some(body_scope),
                                    Some(inner_span),
                                    defining_view,
                                    inner_name.to_string(),
                                    inner_ref,
                                ));
                            }
                        }
                    }
                    Some(
                        Binding::StateValue { .. }
                        | Binding::Component { .. }
                        | Binding::ModuleNamespace { .. }
                        | Binding::I18n
                        | Binding::I18nReady
                        | Binding::I18nT(_)
                        | Binding::AuthAction(_)
                        | Binding::NotificationsAction(_),
                    ) => {}
                    _ => return false,
                }
            }
            pending = next;
        }
        true
    }
}

/// The identifier references of a subtree, with their reference ids.
#[derive(Default)]
struct ReferenceCollector<'v> {
    found: Vec<(&'v str, oxc_syntax::reference::ReferenceId)>,
}

impl<'v> oxc_ast_visit::Visit<'v> for ReferenceCollector<'v> {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'v>) {
        if let Some(reference) = it.reference_id.get() {
            self.found.push((it.name.as_str(), reference));
        }
    }

    fn visit_ts_type(&mut self, _it: &oxc_ast::ast::TSType<'v>) {}

    fn visit_ts_type_annotation(&mut self, _it: &oxc_ast::ast::TSTypeAnnotation<'v>) {}
}

fn stmt_to_helper_def<'a>(
    stmt: &'a Statement<'a>,
    name: &str,
    symbol: SymbolId,
) -> Option<(HelperDef<'a>, Span)> {
    match stmt {
        Statement::FunctionDeclaration(func) => {
            let id = func.id.as_ref()?;
            if id.name != name || id.symbol_id.get() != Some(symbol) {
                return None;
            }
            Some((HelperDef::of_function(id.name.as_str(), func)?, func.span))
        }
        Statement::VariableDeclaration(var_decl) => {
            if var_decl.kind != VariableDeclarationKind::Const {
                return None;
            }
            var_decl.declarations.iter().find_map(|decl| match (&decl.id, &decl.init) {
                (BindingPattern::BindingIdentifier(id), Some(init))
                    if id.name == name && id.symbol_id.get() == Some(symbol) =>
                {
                    Some((HelperDef::of_initializer(id.name.as_str(), init)?, init.span()))
                }
                _ => None,
            })
        }
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::FunctionDeclaration(func) => {
                let id = func.id.as_ref()?;
                if id.name != name || id.symbol_id.get() != Some(symbol) {
                    return None;
                }
                Some((HelperDef::of_function(id.name.as_str(), func)?, func.span))
            }
            Declaration::VariableDeclaration(var_decl) => {
                if var_decl.kind != VariableDeclarationKind::Const {
                    return None;
                }
                var_decl.declarations.iter().find_map(|decl| match (&decl.id, &decl.init) {
                    (BindingPattern::BindingIdentifier(id), Some(init))
                        if id.name == name && id.symbol_id.get() == Some(symbol) =>
                    {
                        Some((HelperDef::of_initializer(id.name.as_str(), init)?, init.span()))
                    }
                    _ => None,
                })
            }
            _ => None,
        },
        _ => None,
    }
}

/// The declared name and the arrow or function expression a top-level
/// `const name = ...` of `program` (exported or not) is initialized with.
fn top_level_function_initializer<'a>(
    program: &'a Program<'a>,
    name: &str,
) -> Option<(&'a str, &'a Expression<'a>)> {
    program.body.iter().find_map(|stmt| {
        let var_decl = match stmt {
            Statement::VariableDeclaration(var_decl) => var_decl,
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::VariableDeclaration(var_decl) => var_decl,
                _ => return None,
            },
            _ => return None,
        };
        if var_decl.kind != VariableDeclarationKind::Const {
            return None;
        }
        var_decl.declarations.iter().find_map(|decl| match (&decl.id, &decl.init) {
            (BindingPattern::BindingIdentifier(id), Some(init))
                if id.name == name && components::is_function_valued(Some(init)) =>
            {
                Some((id.name.as_str(), init))
            }
            _ => None,
        })
    })
}

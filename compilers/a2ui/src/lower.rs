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

//! Single-pass lowering of A2UI surfaces into one `UIScreen`, in place.
//!
//! The walk starts at each surface's `root` and follows child references
//! through the borrowed adjacency list. Every component is visited exactly
//! once and written exactly once: its `UINode` is `push_default()`-ed onto the
//! parent's `children` *inside the screen's arena* and filled field by field.
//! No `UINode` is ever built standalone and copied into its parent, and no
//! intermediate tree exists between the JSON tape and the protobuf.
//!
//! This file holds the walk, the shared property handling and the layout and
//! content components; `controls.rs` holds inputs, buttons, actions, tabs and
//! modals.

use std::collections::HashSet;

use aether_common::DiagnosticSink;
use layout_rust_proto::{
    A11YLiveMode, BindingField, CssAlign, CssJustifyContent, NodeType, SemanticTag, StackDirection,
    UINodeMut,
};

use crate::catalog::{
    is_basic_component, CatalogSchema, ComponentSpec, MemberKind, RESERVED_COMPONENT_KEYS,
};
use crate::diag::{self, Code};
use crate::expr::{self, classify, Dyn, ItemScope};
use crate::json::Value;
use crate::markdown;
use crate::model::Surface;
use crate::CompileOptions;

/// The deepest component nesting lowered. Agents are untrusted, and both
/// mobile renderers recurse over the tree.
pub const MAX_COMPONENT_DEPTH: usize = 64;

/// Spacing scale, in dp (the A2UI basic catalog leaves spacing to the
/// renderer; these match Aether's framework defaults).
pub(crate) const SPACE_SM: f32 = 8.0;
pub(crate) const SPACE_MD: f32 = 12.0;
pub(crate) const SPACE_LG: f32 = 16.0;

/// Design tokens the lowering paints with (`styles/tokens.json`).
pub(crate) const TOKEN_SURFACE: &str = "color-surface";
pub(crate) const TOKEN_BORDER: &str = "color-border";
pub(crate) const TOKEN_TEXT_MUTED: &str = "color-text-muted";

/// Builds a [`Scope`] from disjoint fields of an [`Emitter`], so the scope's
/// shared borrows coexist with the `&mut` diagnostic sink.
macro_rules! scope {
    ($e:expr, $id:expr) => {
        $crate::expr::Scope {
            prefix: &$e.prefix,
            items: &$e.items,
            data: &$e.surface.data,
            file: $e.opts.file,
            component_id: $id,
        }
    };
}
pub(crate) use scope;

/// The lowering state for one surface.
pub(crate) struct Emitter<'a, 'd> {
    pub surface: &'a Surface<'d>,
    pub opts: &'a CompileOptions<'a>,
    pub sink: &'a mut DiagnosticSink,
    /// State-key prefix of this surface's data model.
    pub prefix: String,
    /// Prefix applied to node ids (empty unless several surfaces share a screen).
    pub id_prefix: String,
    /// Enclosing collection scopes, innermost last.
    pub items: Vec<ItemScope>,
    /// Components already lowered (a component is referenced at most once).
    emitted: HashSet<&'d str>,
    /// Components on the current path (cycle detection).
    path: Vec<&'d str>,
    /// How often each component has been lowered: a component referenced
    /// again (a template shared by two lists, a Modal trigger that is also
    /// placed in a column) is lowered again as a new instance whose node ids
    /// carry a `~n` suffix, so every node id stays unique.
    uses: std::collections::HashMap<&'d str, usize>,
    /// The id suffix of the instance being lowered (empty for first uses).
    instance: String,
    /// Whether the parent being lowered set `align` explicitly. The catalog
    /// default is `stretch`, which would stretch every button to the full
    /// width; buttons keep their natural size unless the parent asked.
    pub explicit_align: bool,
    /// Synthetic state the lowering introduces (tabs, modals, local inputs),
    /// seeded into `UIScreen.initial_state`.
    pub extra_state: Vec<(String, layout_rust_proto::LiteralValue)>,
    /// Active component catalog resolved from `createSurface.catalogId`.
    pub active_catalog: CatalogSchema,
    /// Lazily loaded Aether native-views catalog used for Permissive Mode
    /// rescue of custom components not listed in `active_catalog`.
    native_views_catalog: Option<CatalogSchema>,
}

impl<'a, 'd> Emitter<'a, 'd> {
    pub fn new(
        surface: &'a Surface<'d>,
        opts: &'a CompileOptions<'a>,
        sink: &'a mut DiagnosticSink,
        prefix: String,
        id_prefix: String,
        active_catalog: CatalogSchema,
    ) -> Self {
        Self {
            surface,
            opts,
            sink,
            prefix,
            id_prefix,
            items: Vec::new(),
            emitted: HashSet::with_capacity(surface.components.len()),
            path: Vec::with_capacity(16),
            uses: std::collections::HashMap::new(),
            instance: String::new(),
            explicit_align: false,
            extra_state: Vec::new(),
            active_catalog,
            native_views_catalog: None,
        }
    }

    /// The node id for component `id`.
    pub fn node_id(&self, id: &str) -> String {
        let mut out = String::with_capacity(self.id_prefix.len() + id.len() + self.instance.len());
        out.push_str(&self.id_prefix);
        out.push_str(id);
        out.push_str(&self.instance);
        out
    }

    /// Components the walk never reached (reported once, after the walk).
    pub fn unreached(&self) -> Vec<&'d str> {
        let mut out: Vec<&'d str> = self
            .surface
            .components
            .keys()
            .filter(|k| !self.emitted.contains(*k))
            .copied()
            .collect();
        out.sort_unstable();
        out
    }

    /// Lowers component `id` as the next child of `parent`.
    pub fn emit_child(&mut self, parent: &mut UINodeMut<'_>, id: &'d str) {
        let mut children = parent.children_mut();
        let mut node = children.push_default();
        self.emit_into(&mut node, id);
    }

    /// Lowers component `id` into the already-allocated `node`.
    pub fn emit_into(&mut self, node: &mut UINodeMut<'_>, id: &'d str) {
        if self.path.contains(&id) {
            node.set_id(&self.node_id(id));
            diag::component_error(
                self.sink,
                Code::ComponentCycle,
                self.opts.file,
                id,
                &format!("component '{id}' contains itself"),
            );
            node.set_type(NodeType::Box);
            return;
        }
        if self.path.len() >= MAX_COMPONENT_DEPTH {
            node.set_id(&self.node_id(id));
            diag::component_error(
                self.sink,
                Code::TooDeep,
                self.opts.file,
                id,
                &format!("components nest deeper than {MAX_COMPONENT_DEPTH}"),
            );
            node.set_type(NodeType::Box);
            return;
        }
        let Some(comp) = self.surface.component(id) else {
            // Streaming: the child may arrive in a later updateComponents. A
            // placeholder keeps the id, so the update replaces it in place.
            node.set_id(&self.node_id(id));
            diag::component_warning(
                self.sink,
                Code::MissingComponent,
                self.opts.file,
                id,
                &format!("component '{id}' is referenced but not defined (yet)"),
            );
            node.set_type(NodeType::Box);
            return;
        };
        let saved_instance = self.instance.len();
        if !self.emitted.insert(id) {
            let n = self.uses.entry(id).or_insert(1);
            *n += 1;
            let suffix = format!("~{n}");
            self.instance.push_str(&suffix);
        }
        node.set_id(&self.node_id(id));
        let parent_explicit_align = std::mem::replace(&mut self.explicit_align, false);
        if kind_of(comp) == "Button" && !parent_explicit_align {
            node.layout_style_mut().set_align_self(CssAlign::FlexStart);
        }
        let parent_id = self.path.last().copied();
        self.path.push(id);
        let kind = comp.get("component").and_then(|c| c.as_str()).unwrap_or("");
        if kind.is_empty() {
            let msg =
                format!("component '{id}' has no \"component\" type; rendered as an empty box");
            if self.opts.strict {
                diag::component_error(self.sink, Code::UnknownComponent, self.opts.file, id, &msg);
            } else {
                diag::component_warning(
                    self.sink,
                    Code::UnknownComponent,
                    self.opts.file,
                    id,
                    &msg,
                );
            }
            self.unknown_box_fallback(node, id, comp);
        } else if let Some(spec) = self.allowed_component_spec(kind, comp) {
            self.check_composition_constraints(id, kind, spec.as_ref(), parent_id);
            if is_basic_component(kind) {
                self.basic_component(node, id, kind, comp);
            } else {
                self.custom_component(node, id, kind, comp, spec.as_ref());
            }
        } else if self.opts.strict {
            diag::component_error(
                self.sink,
                Code::UnknownComponent,
                self.opts.file,
                id,
                &format!(
                    "component type '{kind}' is not declared in catalog '{}'",
                    self.active_catalog.catalog_id
                ),
            );
            self.unknown_box_fallback(node, id, comp);
        } else if is_basic_component(kind) {
            // A catalog without the basic components (`includesBasic: false`):
            // Aether still implements them, so lower the basic component.
            self.check_composition_constraints(id, kind, None, parent_id);
            diag::component_warning(
                self.sink,
                Code::UnknownComponent,
                self.opts.file,
                id,
                &format!(
                    "component type '{kind}' is not declared in catalog '{}'; lowered as the basic catalog component",
                    self.active_catalog.catalog_id
                ),
            );
            self.basic_component(node, id, kind, comp);
        } else if let Some(spec) = self.rescued_native_view_spec(kind) {
            self.check_composition_constraints(id, kind, Some(&spec), parent_id);
            diag::component_warning(
                self.sink,
                Code::UnknownComponent,
                self.opts.file,
                id,
                &format!(
                    "component type '{kind}' is not declared in catalog '{}'; rescued from registered native views",
                    self.active_catalog.catalog_id
                ),
            );
            self.custom_component(node, id, kind, comp, Some(&spec));
        } else {
            self.check_composition_constraints(id, kind, None, parent_id);
            diag::component_warning(
                self.sink,
                Code::UnknownComponent,
                self.opts.file,
                id,
                &format!(
                    "component type '{kind}' is not in catalog '{}'; rendered as an empty box",
                    self.active_catalog.catalog_id
                ),
            );
            self.unknown_box_fallback(node, id, comp);
        }
        self.common(node, id, comp);
        self.path.pop();
        self.instance.truncate(saved_instance);
        self.explicit_align = parent_explicit_align;
    }

    /// Lowers one of the 18 v1.0 basic catalog components.
    fn basic_component(
        &mut self,
        node: &mut UINodeMut<'_>,
        id: &'d str,
        kind: &str,
        comp: Value<'d>,
    ) {
        match kind {
            "Text" => self.text(node, id, comp),
            "Image" => self.image(node, id, comp),
            "Icon" => self.icon(node, id, comp),
            "Video" => self.media(node, id, comp, NodeType::Video),
            "AudioPlayer" => self.media(node, id, comp, NodeType::Audio),
            "Row" => self.stack(node, id, comp, StackDirection::Horizontal),
            "Column" => self.stack(node, id, comp, StackDirection::Vertical),
            "List" => self.list(node, id, comp),
            "Card" => self.card(node, id, comp),
            "Divider" => self.divider(node, id, comp),
            "Tabs" => self.tabs(node, id, comp),
            "Modal" => self.modal(node, id, comp),
            "Button" => self.button(node, id, comp),
            "TextField" => self.text_field(node, id, comp),
            "CheckBox" => self.check_box(node, id, comp),
            "ChoicePicker" => self.choice_picker(node, id, comp),
            "Slider" => self.slider(node, id, comp),
            "DateTimeInput" => self.date_time(node, id, comp),
            _ => self.unknown_box_fallback(node, id, comp),
        }
    }

    /// Returns `Some(spec)` when `kind` is allowed by the component's own
    /// `catalogId` override (if present) or by `self.active_catalog`.
    fn allowed_component_spec(&self, kind: &str, comp: Value<'d>) -> Option<Option<ComponentSpec>> {
        if let Some(comp_cat_id) =
            comp.get("catalogId").and_then(|c| c.as_str()).map(str::trim).filter(|s| !s.is_empty())
        {
            if comp_cat_id != self.active_catalog.catalog_id {
                if let Ok(cat) =
                    crate::catalog::resolve_surface_catalog(Some(comp_cat_id), self.opts)
                {
                    if cat.allows_component(kind) {
                        return Some(cat.components.get(kind).cloned());
                    }
                }
            }
        }
        if self.active_catalog.allows_component(kind) {
            Some(self.active_catalog.components.get(kind).cloned())
        } else {
            None
        }
    }

    /// Validates `allowedParents` on `child_spec` and `allowedChildren` on the
    /// parent component's spec. The top-level `"root"` component has `"Surface"`
    /// as its implicit parent container.
    fn check_composition_constraints(
        &mut self,
        id: &'d str,
        kind: &str,
        child_spec: Option<&ComponentSpec>,
        parent_id: Option<&'d str>,
    ) {
        let parent_kind = match parent_id {
            None => "Surface",
            Some(pid) => self.surface.component(pid).map(kind_of).unwrap_or(""),
        };
        if let Some(cspec) = child_spec {
            if let Some(allowed_parents) = &cspec.allowed_parents {
                if !parent_kind.is_empty() && !allowed_parents.iter().any(|p| p == parent_kind) {
                    let msg = format!(
                        "Component '{kind}' (id '{id}') is not allowed as a child of '{parent_kind}' (allowedParents: [{}])",
                        allowed_parents.join(", ")
                    );
                    if self.opts.strict {
                        diag::component_error(
                            self.sink,
                            Code::UnallowedParent,
                            self.opts.file,
                            id,
                            &msg,
                        );
                    } else {
                        diag::component_warning(
                            self.sink,
                            Code::UnallowedParent,
                            self.opts.file,
                            id,
                            &msg,
                        );
                    }
                }
            }
        }
        if let Some(pid) = parent_id {
            if !parent_kind.is_empty() {
                let parent_spec = self
                    .surface
                    .component(pid)
                    .and_then(|pcomp| self.allowed_component_spec(parent_kind, pcomp).flatten())
                    .or_else(|| {
                        if !self.opts.strict {
                            self.rescued_native_view_spec(parent_kind)
                        } else {
                            None
                        }
                    });
                if let Some(pspec) = parent_spec {
                    if let Some(allowed_children) = &pspec.allowed_children {
                        if !allowed_children.iter().any(|c| c == kind) {
                            let msg = format!(
                                "Component '{kind}' (id '{id}') is not allowed inside '{parent_kind}' (id '{pid}', allowedChildren: [{}])",
                                allowed_children.join(", ")
                            );
                            if self.opts.strict {
                                diag::component_error(
                                    self.sink,
                                    Code::UnallowedChild,
                                    self.opts.file,
                                    id,
                                    &msg,
                                );
                            } else {
                                diag::component_warning(
                                    self.sink,
                                    Code::UnallowedChild,
                                    self.opts.file,
                                    id,
                                    &msg,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    fn rescued_native_view_spec(&mut self, kind: &str) -> Option<ComponentSpec> {
        if kind.is_empty() {
            return None;
        }
        if self.native_views_catalog.is_none() {
            self.native_views_catalog =
                Some(crate::catalog::discover_native_views_catalog_for_opts(self.opts));
        }
        self.native_views_catalog.as_ref()?.components.get(kind).cloned()
    }

    fn unknown_box_fallback(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        node.set_type(NodeType::Box);
        if let Some(child) = comp.get("child").and_then(|c| c.as_str()) {
            self.emit_child(node, child);
        }
        if comp.get("children").is_some() {
            self.child_list(node, id, comp.get("children"));
        }
    }

    /// Lowers a catalog-declared (or Permissive-Mode rescued) custom component
    /// into a `NodeType::NativeView` with `custom_type = kind`.
    fn custom_component(
        &mut self,
        node: &mut UINodeMut<'_>,
        id: &'d str,
        kind: &str,
        comp: Value<'d>,
        spec: Option<&ComponentSpec>,
    ) {
        node.set_type(NodeType::NativeView);
        node.set_custom_type(kind);

        if let Some(s) = spec {
            for req in &s.required {
                if RESERVED_COMPONENT_KEYS.contains(&req.as_str()) {
                    continue;
                }
                if comp.get(req).is_none() {
                    diag::component_warning(
                        self.sink,
                        Code::InvalidProperty,
                        self.opts.file,
                        id,
                        &format!("{kind} requires \"{req}\""),
                    );
                }
            }
        }

        for (k, v) in comp.members() {
            if RESERVED_COMPONENT_KEYS.contains(&k) {
                continue;
            }
            let declared = spec.and_then(|s| s.members.get(k));
            // A declared prop is data even when its value happens to carry an
            // `event` key (an object-typed prop); `action` and declared events
            // are always actions; undeclared members are sniffed by shape.
            let is_action = match declared {
                Some(MemberKind::Action) => true,
                Some(MemberKind::Prop(_)) => false,
                None => {
                    k == "action"
                        || (v.is_object()
                            && (v.get("event").is_some() || v.get("functionCall").is_some()))
                }
            };
            if let Some(s) = spec {
                if declared.is_none() && k != "action" && !s.allow_additional_properties {
                    diag::component_warning(
                        self.sink,
                        Code::UnknownField,
                        self.opts.file,
                        id,
                        &format!("property '{k}' is not declared on custom component '{kind}'"),
                    );
                }
            }
            if is_action {
                let trigger = if k == "action" { "onClick" } else { k };
                self.action_with_trigger(node, id, trigger, v);
                continue;
            }
            match classify(v) {
                Dyn::Literal(lit) => {
                    if let Some(MemberKind::Prop(prop_type)) = declared {
                        if let Err(expected) = prop_type.validate_literal(lit) {
                            diag::component_warning(
                                self.sink,
                                Code::InvalidProperty,
                                self.opts.file,
                                id,
                                &format!(
                                    "invalid value for property '{k}' on '{kind}' (expected {expected})"
                                ),
                            );
                        }
                    }
                    node.component_props_mut().insert(k, crate::data::literal(lit));
                }
                Dyn::Path(path) => {
                    if path.starts_with('/') || self.items.is_empty() {
                        let segs = crate::data::pointer_segments(path);
                        if !segs.iter().any(|s| crate::data::is_index_segment(s)) {
                            let rel = crate::data::join_key(&segs);
                            if let Some(leaf) = self.surface.data.leaf(&rel) {
                                let mut lit = crate::data::literal(leaf);
                                for patch in self.surface.data.patches_for(&rel) {
                                    crate::data::apply_list_patch(
                                        &mut lit,
                                        &patch.segments,
                                        patch.value,
                                    );
                                }
                                node.component_props_mut().insert(k, lit);
                            }
                        }
                    }
                    let mut bindings = node.state_bindings_mut();
                    let mut b = bindings.push_default();
                    b.set_key(k);
                    expr::write_value(&scope!(self, id), v, &mut b.ast_mut(), self.sink);
                }
                Dyn::Call(_) => {
                    let mut bindings = node.state_bindings_mut();
                    let mut b = bindings.push_default();
                    b.set_key(k);
                    expr::write_value(&scope!(self, id), v, &mut b.ast_mut(), self.sink);
                }
            }
        }

        // Contract 4 container native views (`"children": true`) lower authored
        // `child` / `children` directly as child nodes, and optional `fallback`
        // child ID into a `FALLBACK` node. Leaf native views (Contract 3) treat
        // A2UI `child` / `children` as the `FALLBACK` shown when a renderer
        // doesn't implement the component.
        let child = comp.get("child").and_then(|c| c.as_str());
        let children = comp.get("children");
        let fallback_ref = comp.get("fallback").and_then(|c| c.as_str());
        if spec.is_some_and(|s| s.accepts_children) {
            if let Some(child) = child {
                self.emit_child(node, child);
            }
            if children.is_some() {
                self.child_list(node, id, children);
            }
            if let Some(fb_id) = fallback_ref {
                let fallback_id = format!("{}__fallback", self.node_id(id));
                let mut kids = node.children_mut();
                let mut fallback = kids.push_default();
                fallback.set_type(NodeType::Fallback);
                fallback.set_id(&fallback_id);
                self.emit_child(&mut fallback, fb_id);
            }
        } else if child.is_some() || children.is_some() || fallback_ref.is_some() {
            let fallback_id = format!("{}__fallback", self.node_id(id));
            let mut kids = node.children_mut();
            let mut fallback = kids.push_default();
            fallback.set_type(NodeType::Fallback);
            fallback.set_id(&fallback_id);
            if let Some(child) = child {
                self.emit_child(&mut fallback, child);
            }
            if children.is_some() {
                self.child_list(&mut fallback, id, children);
            }
            if let Some(fb_id) = fallback_ref {
                self.emit_child(&mut fallback, fb_id);
            }
        }
        self.validation(node, id, comp);
    }

    // -----------------------------------------------------------------------
    // Shared properties.
    // -----------------------------------------------------------------------

    /// `ComponentCommon` (`accessibility`) and the catalog-wide `weight`.
    fn common(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        if let Some(w) = comp.get("weight").and_then(|w| w.as_f64()) {
            if w > 0.0 {
                let mut ls = node.layout_style_mut();
                ls.set_flex_grow(w as f32);
                ls.set_flex_shrink(1.0);
                ls.flex_basis_mut().set_dp(0.0);
                ls.min_width_mut().set_dp(0.0);
            }
        }
        let Some(a11y) = comp.get("accessibility").filter(|a| a.is_object()) else { return };
        if let Some(label) = a11y.get("label") {
            self.string_prop(node, id, label, |n, s| n.set_a11y_label(s), BindingField::A11YLabel);
        }
        if let Some(desc) = a11y.get("description") {
            self.string_prop(node, id, desc, |n, s| n.set_a11y_hint(s), BindingField::A11YHint);
        }
        match a11y.get("live").and_then(|l| l.as_str()) {
            Some("polite") => node.set_a11y_live(A11YLiveMode::A11YLivePolite),
            Some("assertive") => node.set_a11y_live(A11YLiveMode::A11YLiveAssertive),
            _ => {}
        }
        if let Some(hidden) = a11y.get("hidden") {
            match classify(hidden) {
                Dyn::Literal(l) => node.set_a11y_hidden(
                    l.as_bool()
                        .or_else(|| l.get("valid").and_then(|v| v.as_bool()))
                        .unwrap_or(false),
                ),
                _ => {
                    let mut bindings = node.state_bindings_mut();
                    let mut b = bindings.push_default();
                    b.set_field(BindingField::A11YHidden);
                    expr::write_boolean(&scope!(self, id), hidden, &mut b.ast_mut(), self.sink);
                }
            }
        }
    }

    /// Appends a `StateBinding` of `field` to the dynamic value `v`.
    pub fn bind(
        &mut self,
        node: &mut UINodeMut<'_>,
        id: &'d str,
        field: BindingField,
        v: Value<'d>,
    ) {
        let mut bindings = node.state_bindings_mut();
        let mut b = bindings.push_default();
        b.set_field(field);
        expr::write_value(&scope!(self, id), v, &mut b.ast_mut(), self.sink);
    }

    /// A `DynamicString` property: a literal sets the static field in place,
    /// anything else binds `field`.
    pub fn string_prop(
        &mut self,
        node: &mut UINodeMut<'_>,
        id: &'d str,
        v: Value<'d>,
        set: impl FnOnce(&mut UINodeMut<'_>, &str),
        field: BindingField,
    ) {
        match classify(v) {
            Dyn::Literal(l) => {
                if let Some(s) = l.as_str() {
                    set(node, s);
                } else if l.is_number() || l.as_bool().is_some() {
                    set(node, &l.to_json());
                }
            }
            _ => self.bind(node, id, field, v),
        }
    }

    // -----------------------------------------------------------------------
    // Children.
    // -----------------------------------------------------------------------

    /// A `ChildList`: static ids, or a `{componentId, path}` template that
    /// becomes a `NODE_TYPE_EACH` repeater over a list-valued state key.
    pub fn child_list(
        &mut self,
        node: &mut UINodeMut<'_>,
        id: &'d str,
        children: Option<Value<'d>>,
    ) {
        let Some(children) = children else { return };
        if children.is_array() {
            for child in children.elements() {
                match child.as_str() {
                    Some(cid) => self.emit_child(node, cid),
                    None => diag::component_warning(
                        self.sink,
                        Code::InvalidProperty,
                        self.opts.file,
                        id,
                        "ChildList entries must be component id strings",
                    ),
                }
            }
            return;
        }
        let template = children.get("componentId").and_then(|c| c.as_str());
        let path = children.get("path").and_then(|p| p.as_str());
        let (Some(template), Some(path)) = (template, path) else {
            diag::component_warning(
                self.sink,
                Code::InvalidProperty,
                self.opts.file,
                id,
                "a ChildList template requires \"componentId\" and \"path\"",
            );
            return;
        };
        let Some(items_key) = self.items_key(id, path) else { return };
        let depth = self.items.len();
        let scope = ItemScope {
            item_var: if depth == 0 { "item".to_string() } else { format!("item_{depth}") },
            index_var: if depth == 0 { "index".to_string() } else { format!("index_{depth}") },
        };
        let each_id = format!("{}__each", self.node_id(id));
        let mut kids = node.children_mut();
        let mut each = kids.push_default();
        each.set_id(&each_id);
        each.set_type(NodeType::Each);
        {
            let mut rep = each.repeater_mut();
            rep.set_items_state_key(&items_key);
            rep.set_item_variable_name(&scope.item_var);
            rep.set_index_variable_name(&scope.index_var);
        }
        self.items.push(scope);
        self.emit_child(&mut each, template);
        self.items.pop();
    }

    /// The repeater source for a template `path`: a flat state key, or a
    /// field of the enclosing row (`item.menu`) for a nested template.
    fn items_key(&mut self, id: &'d str, path: &str) -> Option<String> {
        let segs = crate::data::pointer_segments(path);
        if segs.iter().any(|s| crate::data::is_index_segment(s)) {
            diag::component_warning(
                self.sink,
                Code::UnsupportedExpression,
                self.opts.file,
                id,
                &format!("template path '{path}' indexes into a list; iterate a list-valued path instead"),
            );
            return None;
        }
        if !path.starts_with('/') {
            if let Some(outer) = self.items.last() {
                let mut key = outer.item_var.clone();
                for s in &segs {
                    key.push('.');
                    key.push_str(s);
                }
                return Some(key);
            }
        }
        Some(expr::state_key(&self.prefix, &crate::data::join_key(&segs)))
    }

    // -----------------------------------------------------------------------
    // Content.
    // -----------------------------------------------------------------------

    fn text(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        node.set_type(NodeType::Text);
        let variant = comp.get("variant").and_then(|v| v.as_str()).unwrap_or("body");
        let mut heading = 0u8;
        match comp.get("text").map(classify) {
            Some(Dyn::Literal(l)) => {
                let raw = l.as_str().map(str::to_string).unwrap_or_else(|| {
                    if l.is_null() {
                        String::new()
                    } else {
                        l.to_json()
                    }
                });
                let rich = markdown::parse(&raw);
                heading = rich.heading;
                node.set_text_value(&rich.text);
                let mut runs = node.styled_runs_mut();
                for r in &rich.runs {
                    let mut run = runs.push_default();
                    run.set_start_index(r.start as i32);
                    run.set_length(r.len as i32);
                    if r.bold {
                        run.set_weight(700);
                    }
                    if r.italic {
                        run.set_italic(true);
                    }
                    if r.code {
                        run.set_monospace(true);
                        run.set_semantic_tag(SemanticTag::Code);
                    }
                    if let Some(url) = &r.link {
                        run.set_link_url(url);
                    }
                }
            }
            Some(Dyn::Call(call)) if format_string_template(call).is_some() => {
                // A formatString template is Markdown too: its heading marker
                // is static, so it still sets the heading level; inline
                // markers in its literal text are dropped (a bound string
                // carries no styled runs).
                let template = format_string_template(call).unwrap_or("");
                let rich = markdown::parse(template.split("${").next().unwrap_or(""));
                let body = if rich.heading > 0 {
                    heading = rich.heading;
                    let t = template.trim_start();
                    t[t.bytes().take_while(|&b| b == b'#').count()..].trim_start()
                } else {
                    template
                };
                let mut bindings = node.state_bindings_mut();
                let mut b = bindings.push_default();
                b.set_field(BindingField::Value);
                expr::write_template_with(
                    &scope!(self, id),
                    body,
                    &mut b.ast_mut(),
                    self.sink,
                    &|s| markdown::parse(s).text,
                );
            }
            Some(_) => {
                let v = comp.get("text").unwrap_or(comp);
                self.bind(node, id, BindingField::Value, v);
            }
            None => {
                diag::component_warning(
                    self.sink,
                    Code::InvalidProperty,
                    self.opts.file,
                    id,
                    "Text requires \"text\"",
                );
            }
        }
        // `h1`..`h5` are v0.9 variants; v1.0 writes headings as Markdown. On
        // v1.0 surfaces they are honored with a warning because agents still
        // emit them; on v0.9 surfaces `h1`..`h5` are standard.
        if heading == 0 {
            if let Some(level) = variant
                .strip_prefix('h')
                .and_then(|n| n.parse::<u8>().ok())
                .filter(|n| (1..=6).contains(n))
            {
                if !self.surface.is_v09() || level == 6 {
                    diag::component_warning(
                        self.sink,
                        Code::InvalidProperty,
                        self.opts.file,
                        id,
                        &format!("Text variant '{variant}' is not in the v1.0 basic catalog (use Markdown '#' headings)"),
                    );
                }
                heading = level;
            } else if variant != "body" && variant != "caption" {
                diag::component_warning(
                    self.sink,
                    Code::InvalidProperty,
                    self.opts.file,
                    id,
                    &format!("unknown Text variant '{variant}'"),
                );
            }
        }
        if heading > 0 {
            let (tag, size, weight) = match heading {
                1 => (SemanticTag::H1, 28.0, 700),
                2 => (SemanticTag::H2, 24.0, 700),
                3 => (SemanticTag::H3, 20.0, 600),
                4 => (SemanticTag::H4, 18.0, 600),
                5 => (SemanticTag::H5, 16.0, 600),
                _ => (SemanticTag::H6, 14.0, 600),
            };
            node.set_semantic_tag(tag);
            node.set_a11y_heading_level(heading as i32);
            let mut ts = node.layout_style_mut();
            let mut ts = ts.text_style_mut();
            ts.font_size_mut().set_dp(size);
            ts.set_font_weight(weight);
        } else if variant == "caption" {
            node.set_semantic_tag(SemanticTag::Small);
            let mut ls = node.layout_style_mut();
            let mut ts = ls.text_style_mut();
            ts.font_size_mut().set_dp(12.0);
            ts.color_mut().set_token_key(TOKEN_TEXT_MUTED);
        } else {
            node.set_semantic_tag(SemanticTag::P);
        }
    }

    fn image(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        node.set_type(NodeType::Image);
        node.set_semantic_tag(SemanticTag::Img);
        match comp.get("url") {
            Some(url) => self.string_prop(node, id, url, |n, s| n.set_url(s), BindingField::Url),
            None => diag::component_warning(
                self.sink,
                Code::InvalidProperty,
                self.opts.file,
                id,
                "Image requires \"url\"",
            ),
        }
        match comp.get("description") {
            Some(d) => {
                self.string_prop(node, id, d, |n, s| n.set_image_alt(s), BindingField::ImageAlt);
            }
            // An image without a description is decorative.
            None => node.set_a11y_hidden(true),
        }
        let fit = match comp.get("fit").and_then(|f| f.as_str()).unwrap_or("fill") {
            "contain" | "scaleDown" => "contain",
            "cover" => "cover",
            "none" => "none",
            _ => "fill",
        };
        node.set_image_aspect_scale(fit);
        let variant = comp.get("variant").and_then(|v| v.as_str()).unwrap_or("mediumFeature");
        let mut ls = node.layout_style_mut();
        match variant {
            "icon" => {
                ls.width_mut().set_dp(24.0);
                ls.height_mut().set_dp(24.0);
            }
            "avatar" => {
                ls.width_mut().set_dp(40.0);
                ls.height_mut().set_dp(40.0);
                set_radius(&mut ls.radius_mut(), 20.0);
            }
            "smallFeature" => {
                ls.width_mut().set_dp(96.0);
                ls.height_mut().set_dp(96.0);
            }
            "largeFeature" => {
                ls.width_mut().set_percentage(1.0);
                ls.height_mut().set_dp(240.0);
            }
            "header" => {
                ls.width_mut().set_percentage(1.0);
                ls.height_mut().set_dp(200.0);
            }
            _ => {
                ls.width_mut().set_percentage(1.0);
                ls.height_mut().set_dp(160.0);
            }
        }
        if variant != "avatar" && variant != "icon" {
            set_radius(&mut ls.radius_mut(), SPACE_SM);
        }
    }

    fn icon(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        let Some(name) = comp.get("name") else {
            diag::component_warning(
                self.sink,
                Code::InvalidProperty,
                self.opts.file,
                id,
                "Icon requires \"name\"",
            );
            node.set_type(NodeType::Icon);
            return;
        };
        if let Some(svg) = name.get("svgPath") {
            node.set_type(NodeType::Svg);
            node.set_a11y_hidden(true);
            let mut ls = node.layout_style_mut();
            ls.width_mut().set_dp(24.0);
            ls.height_mut().set_dp(24.0);
            let mut root = node.svg_element_mut();
            root.set_type(layout_rust_proto::SvgElementType::Svg);
            root.set_view_box("0 0 24 24");
            let mut kids = root.children_mut();
            let mut path = kids.push_default();
            path.set_type(layout_rust_proto::SvgElementType::Path);
            expr::write_value(&scope!(self, id), svg, &mut path.d_mut(), self.sink);
            expr::cstr(&mut path.fill_mut(), "currentColor");
            return;
        }
        node.set_type(NodeType::Icon);
        node.set_a11y_hidden(true);
        match classify(name) {
            Dyn::Literal(l) => {
                let raw = l.as_str().unwrap_or("help");
                node.set_text_value(&icon_name(raw));
            }
            _ => self.bind(node, id, BindingField::Value, name),
        }
    }

    fn media(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>, kind: NodeType) {
        node.set_type(kind);
        match comp.get("url") {
            Some(url) => {
                self.string_prop(node, id, url, |n, s| n.set_media_src(s), BindingField::Url)
            }
            None => diag::component_warning(
                self.sink,
                Code::InvalidProperty,
                self.opts.file,
                id,
                "media components require \"url\"",
            ),
        }
        node.set_media_controls_visible(true);
        if kind == NodeType::Video {
            node.set_plays_inline(true);
            if let Some(poster) = comp.get("posterUrl") {
                self.string_prop(
                    node,
                    id,
                    poster,
                    |n, s| n.set_media_poster(s),
                    BindingField::MediaPoster,
                );
            }
            let mut ls = node.layout_style_mut();
            ls.width_mut().set_percentage(1.0);
            ls.set_aspect_ratio(16.0 / 9.0);
        } else if let Some(desc) = comp.get("description") {
            self.string_prop(node, id, desc, |n, s| n.set_a11y_label(s), BindingField::A11YLabel);
        }
    }

    // -----------------------------------------------------------------------
    // Layout.
    // -----------------------------------------------------------------------

    fn stack(
        &mut self,
        node: &mut UINodeMut<'_>,
        id: &'d str,
        comp: Value<'d>,
        dir: StackDirection,
    ) {
        node.set_type(NodeType::Stack);
        {
            let mut ls = node.layout_style_mut();
            ls.set_direction(dir);
            ls.gap_mut().set_dp(SPACE_SM);
            let justify = comp.get("justify").and_then(|j| j.as_str()).unwrap_or("start");
            ls.set_justify_content(justify_of(justify));
            let align = comp.get("align").and_then(|a| a.as_str()).unwrap_or("stretch");
            ls.set_align_items(align_of(align));
            if dir == StackDirection::Vertical
                || matches!(
                    justify,
                    "spaceBetween" | "spaceAround" | "spaceEvenly" | "center" | "end"
                )
            {
                ls.width_mut().set_percentage(1.0);
            }
        }
        self.explicit_align = comp.get("align").is_some();
        self.child_list(node, id, comp.get("children"));
    }

    fn list(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        let horizontal = comp.get("direction").and_then(|d| d.as_str()) == Some("horizontal");
        let align = comp.get("align").and_then(|a| a.as_str()).unwrap_or("stretch");
        if !horizontal {
            // The screen already scrolls vertically; a nested vertical scroll
            // view of unbounded height is a layout hazard on mobile, so a
            // vertical List is a column.
            node.set_type(NodeType::Stack);
            node.set_a11y_role("list");
            let mut ls = node.layout_style_mut();
            ls.set_direction(StackDirection::Vertical);
            ls.gap_mut().set_dp(SPACE_MD);
            ls.set_align_items(align_of(align));
            ls.width_mut().set_percentage(1.0);
            drop(ls);
            self.explicit_align = comp.get("align").is_some();
            self.child_list(node, id, comp.get("children"));
            return;
        }
        node.set_type(NodeType::ScrollView);
        node.set_scroll_indicator_visible(false);
        {
            let mut ls = node.layout_style_mut();
            ls.set_direction(StackDirection::Horizontal);
            ls.width_mut().set_percentage(1.0);
        }
        let inner_id = format!("{}__row", self.node_id(id));
        let mut kids = node.children_mut();
        let mut row = kids.push_default();
        row.set_id(&inner_id);
        row.set_type(NodeType::Stack);
        {
            let mut ls = row.layout_style_mut();
            ls.set_direction(StackDirection::Horizontal);
            ls.gap_mut().set_dp(SPACE_MD);
            ls.set_align_items(align_of(align));
        }
        self.child_list(&mut row, id, comp.get("children"));
    }

    fn card(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        node.set_type(NodeType::Stack);
        node.set_semantic_tag(SemanticTag::Article);
        {
            let mut ls = node.layout_style_mut();
            ls.set_direction(StackDirection::Vertical);
            ls.width_mut().set_percentage(1.0);
            set_card_surface(&mut ls);
        }
        match comp.get("child").and_then(|c| c.as_str()) {
            Some(child) => self.emit_child(node, child),
            None => diag::component_warning(
                self.sink,
                Code::InvalidProperty,
                self.opts.file,
                id,
                "Card requires \"child\"",
            ),
        }
    }

    fn divider(&mut self, node: &mut UINodeMut<'_>, _id: &'d str, comp: Value<'d>) {
        node.set_type(NodeType::Box);
        node.set_a11y_role("separator");
        let vertical = comp.get("axis").and_then(|a| a.as_str()) == Some("vertical");
        if !vertical {
            node.set_semantic_tag(SemanticTag::Hr);
        }
        let mut ls = node.layout_style_mut();
        ls.background_color_mut().set_token_key(TOKEN_BORDER);
        if vertical {
            ls.width_mut().set_dp(1.0);
            ls.set_align_self(CssAlign::Stretch);
        } else {
            ls.height_mut().set_dp(1.0);
            ls.width_mut().set_percentage(1.0);
        }
    }
}

/// All four corners of `r` rounded by `dp`.
pub(crate) fn set_radius(r: &mut layout_rust_proto::BorderRadiusInfoMut<'_>, dp: f32) {
    r.top_left_mut().set_dp(dp);
    r.top_right_mut().set_dp(dp);
    r.bottom_left_mut().set_dp(dp);
    r.bottom_right_mut().set_dp(dp);
}

/// All four edges of `e` set to `dp`.
pub(crate) fn set_insets(e: &mut layout_rust_proto::EdgeInsetsMut<'_>, dp: f32) {
    e.top_mut().set_dp(dp);
    e.right_mut().set_dp(dp);
    e.bottom_mut().set_dp(dp);
    e.left_mut().set_dp(dp);
}

fn set_hairline(side: &mut layout_rust_proto::BorderSideMut<'_>) {
    side.set_width(1.0);
    side.width_dim_mut().set_dp(1.0);
    side.set_style(layout_rust_proto::BorderStyle::Solid);
    side.color_mut().set_token_key(TOKEN_BORDER);
}

/// Card chrome: padding, rounded corners, a hairline border, surface fill.
pub(crate) fn set_card_surface(ls: &mut layout_rust_proto::LayoutStyleMut<'_>) {
    set_insets(&mut ls.padding_mut(), SPACE_LG);
    set_radius(&mut ls.radius_mut(), SPACE_MD);
    ls.gap_mut().set_dp(SPACE_SM);
    ls.background_color_mut().set_token_key(TOKEN_SURFACE);
    set_hairline(&mut ls.border_mut());
}

/// A component's `component` type name.
fn kind_of(comp: Value<'_>) -> &str {
    comp.get("component").and_then(|c| c.as_str()).unwrap_or("")
}

/// The literal template of a `formatString` call, if it has one.
fn format_string_template<'d>(call: Value<'d>) -> Option<&'d str> {
    if expr::call_name(call) != Some("formatString") {
        return None;
    }
    let value = call.get("args")?.get("value")?;
    match classify(value) {
        Dyn::Literal(l) => l.as_str(),
        _ => None,
    }
}

fn justify_of(j: &str) -> CssJustifyContent {
    match j {
        "center" => CssJustifyContent::Center,
        "end" => CssJustifyContent::FlexEnd,
        "spaceBetween" => CssJustifyContent::SpaceBetween,
        "spaceAround" => CssJustifyContent::SpaceAround,
        "spaceEvenly" => CssJustifyContent::SpaceEvenly,
        "stretch" => CssJustifyContent::Stretch,
        _ => CssJustifyContent::FlexStart,
    }
}

fn align_of(a: &str) -> CssAlign {
    match a {
        "start" => CssAlign::FlexStart,
        "center" => CssAlign::Center,
        "end" => CssAlign::FlexEnd,
        _ => CssAlign::Stretch,
    }
}

/// A basic-catalog icon name (`calendarToday`) as an Aether icon key: the
/// semantic name when the shared icon table knows it (so iOS gets the SF
/// Symbol), else the Material Symbols name.
pub(crate) fn icon_name(raw: &str) -> String {
    let material = match raw {
        "play" => "play_arrow".to_string(),
        "rewind" => "fast_rewind".to_string(),
        "favoriteOff" => "favorite_border".to_string(),
        "starOff" => "star_border".to_string(),
        other => camel_to_snake(other),
    };
    if aether_common::icons::table().find(&material).is_some() {
        material
    } else {
        format!("{}{}", aether_common::icons::MATERIAL_PREFIX, material)
    }
}

fn camel_to_snake(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for (i, c) in s.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_names_map_to_material_snake_case() {
        assert_eq!(camel_to_snake("calendarToday"), "calendar_today");
        assert!(icon_name("calendarToday").ends_with("calendar_today"));
        assert!(icon_name("play").ends_with("play_arrow"));
    }
}

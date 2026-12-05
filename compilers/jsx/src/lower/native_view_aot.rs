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

//! Build-time lowering of native views whose package ships an ahead-of-time
//! compiler (manifest `aot`, native_views/README.md §8.3).
//!
//! The same steps for every such package, driven by its manifest: resolve the
//! view's source (an inline prop or a checked-in file), fold its static props,
//! decide whether it needs the package's client runtime, run the package's
//! compiler, and either rewrite the node to a zero-JS `NodeType::Svg` (Tier 1)
//! or keep the native view with the drawing as its first paint (Tier 3).
//! Nothing here names a package.

use super::*;
use aether_common::constants::{CLASS_BUTTON, CLASS_BUTTON_OUTLINE, TRIGGER_TAP};
use aether_native_view_aot_registry::{AotRequest, AotSeverity, NativeViewAot};
use layout_rust_proto::{DimensionValue, LayoutDirection, StackDirection};
use oxc_syntax::operator::{BinaryOperator, UnaryOperator};

/// The hit-region count above which a view with handlers keeps its client
/// runtime, when the manifest does not say.
const DEFAULT_MAX_HIT_REGIONS: usize = 200;

/// Classes and state the host gives every package's Tier-1 output.
const CLASS_SVG: &str = "ae-nv-svg";
const CLASS_SOURCE: &str = "ae-nv-source";
const CLASS_CARD: &str = "ae-nv-card";
const SOURCE_STATE_PREFIX: &str = "__ae_nv_src_";

/// Whether the package ships its client runtime (manifest `aot.client_runtime`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ClientRuntime {
    /// Only views that need it keep it.
    Auto,
    /// Every view keeps it.
    Enabled,
    /// No view may need it.
    Disabled,
}

impl ClientRuntime {
    pub(crate) fn parse(raw: Option<&str>) -> Self {
        match raw.unwrap_or("auto") {
            "enabled" => Self::Enabled,
            "disabled" => Self::Disabled,
            _ => Self::Auto,
        }
    }
}

/// One event hit regions dispatch (manifest `aot.hit_events`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HitEvent {
    pub event: String,
    /// Selects this event's handler by `$event.kind` when several merge.
    pub kind: Option<String>,
}

/// A package's `aot` block, parsed.
#[derive(Clone, Debug)]
pub(crate) struct AotSpec {
    pub package: String,
    pub component: String,
    pub source_prop: String,
    pub file_prop: Option<String>,
    pub extensions: Vec<String>,
    pub inputs: Vec<String>,
    pub client_only_props: Vec<String>,
    pub client_only_events: Vec<String>,
    pub hit_events: Vec<HitEvent>,
    /// Script handlers on hit events need the client runtime (`"client"`);
    /// otherwise only handlers that must merge do.
    pub script_handlers_need_client: bool,
    pub max_hit_regions: usize,
    pub source_toggle_prop: Option<String>,
    pub client_runtime: ClientRuntime,
    /// `(name, type)` for every manifest prop, in manifest order.
    pub props: Vec<(String, String)>,
    /// Every manifest event.
    pub events: Vec<String>,
}

fn str_list(v: Option<&serde_json::Value>) -> Vec<String> {
    v.and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

impl AotSpec {
    /// `manifest`'s `aot` block, or `None` when it has none.
    pub(crate) fn from_manifest(manifest: &serde_json::Value) -> Option<Self> {
        let aot = manifest.get("aot")?.as_object()?;
        let source = aot.get("source");
        let s = |v: Option<&serde_json::Value>| v.and_then(|v| v.as_str()).map(String::from);
        Some(Self {
            package: s(manifest.get("name")).unwrap_or_default(),
            component: s(manifest.get("component")).unwrap_or_default(),
            source_prop: s(source.and_then(|v| v.get("prop"))).unwrap_or_else(|| "code".into()),
            file_prop: s(source.and_then(|v| v.get("file_prop"))),
            extensions: str_list(source.and_then(|v| v.get("extensions"))),
            inputs: str_list(aot.get("inputs")),
            client_only_props: str_list(aot.get("client_only_props")),
            client_only_events: str_list(aot.get("client_only_events")),
            hit_events: aot
                .get("hit_events")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|h| {
                            Some(HitEvent {
                                event: h.get("event")?.as_str()?.to_string(),
                                kind: s(h.get("kind")),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
            script_handlers_need_client: aot.get("script_handlers").and_then(|v| v.as_str())
                == Some("client"),
            max_hit_regions: aot
                .get("max_hit_regions")
                .and_then(|v| v.as_u64())
                .map_or(DEFAULT_MAX_HIT_REGIONS, |n| n as usize),
            source_toggle_prop: s(aot.get("source_toggle_prop")),
            client_runtime: ClientRuntime::parse(
                aot.get("client_runtime").and_then(|v| v.as_str()),
            ),
            props: manifest
                .get("props")
                .and_then(|p| p.as_object())
                .map(|o| {
                    o.iter()
                        .map(|(k, v)| {
                            let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("any");
                            (k.clone(), ty.to_string())
                        })
                        .collect()
                })
                .unwrap_or_default(),
            events: manifest
                .get("events")
                .and_then(|e| e.as_object())
                .map(|o| o.keys().cloned().collect())
                .unwrap_or_default(),
        })
    }

    fn prop_type(&self, name: &str) -> &str {
        self.props.iter().find(|(k, _)| k == name).map_or("any", |(_, t)| t.as_str())
    }

    /// The hit event a trigger feeds: its own entry, or the first for `onTap`.
    fn hit_event_index(&self, trigger: &str) -> Option<usize> {
        if trigger == TRIGGER_TAP {
            return (!self.hit_events.is_empty()).then_some(0);
        }
        self.hit_events.iter().position(|h| h.event == trigger)
    }

    /// `"`.d3.js`"` / `"a checked-in file"`, for messages.
    fn file_kind(&self) -> String {
        match self.extensions.first() {
            Some(ext) => format!("`{ext}` file"),
            None => "checked-in file".to_string(),
        }
    }
}

/// Where the view's source came from, for diagnostics.
struct SourceOrigin {
    code: String,
    diag_file: String,
    is_external_file: bool,
    jsx_line_offset: usize,
    attr_span: Span,
}

#[inline]
fn dp_val(value: f32) -> DimensionValue {
    let mut d = DimensionValue::new();
    d.set_dp(value);
    d
}

#[inline]
fn pct_val(percent: f32) -> DimensionValue {
    let mut d = DimensionValue::new();
    d.set_percentage(percent / 100.0);
    d
}

fn remove_node_state_bindings_by_keys(node: &mut UINodeMut<'_>, drop_keys: &[&str]) {
    let mut kept = Vec::new();
    for b in node.state_bindings().iter() {
        let key = aether_style_kv::effective_binding_key(b);
        if !drop_keys.contains(&key) {
            kept.push(b.to_owned());
        }
    }
    if kept.len() != node.state_bindings().len() {
        node.state_bindings_mut().clear();
        for b in kept {
            node.state_bindings_mut().push(b);
        }
    }
}

fn has_state_binding_key(node: UINodeView<'_>, target: &str) -> bool {
    node.state_bindings().iter().any(|b| aether_style_kv::effective_binding_key(b) == target)
}

fn add_class_once(node: &mut UINodeMut<'_>, class_name: &str) {
    let exists = node.class_selectors().iter().any(|c| c.to_str().unwrap_or("") == class_name);
    if !exists {
        node.class_selectors_mut().push(class_name);
    }
}

fn sanitize_state_suffix(id: &str) -> String {
    let out: String = id
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() || ch == '_' { ch } else { '_' })
        .collect();
    if out.is_empty() {
        "0".to_string()
    } else {
        out
    }
}

/// Whether `action` is commands alone (no script, web script or data-bound
/// commands), so it can run inside a `COMMAND_TYPE_CONDITIONAL`.
fn is_plain_command_action(action: layout_rust_proto::ActionView<'_>) -> bool {
    action.script_payload().is_empty()
        && action.trusted_web_script().is_empty()
        && !action.has_commands_ref()
}

/// Rewrites `node` into a `<pre>` listing of the view's source.
fn init_source_fallback(node: &mut UINodeMut<'_>, component: &str, source: &str) {
    node.set_type(NodeType::Text);
    node.set_custom_type("");
    node.component_props_mut().clear();
    node.children_mut().clear();
    node.actions_mut().clear();
    node.set_semantic_tag(SemanticTag::Pre);
    node.set_text_value(source.trim());
    add_class_once(node, CLASS_SOURCE);
    node.layout_style_mut().set_layout_direction(LayoutDirection::Ltr);
    node.layout_style_mut().text_style_mut().set_font_family("monospace");
    if !node.layout_style().has_max_width() {
        node.layout_style_mut().set_max_width(pct_val(100.0));
    }
    if node.a11y_label().is_empty() {
        node.set_a11y_label(&format!("{component} source"));
    }
}

/// `node`'s component props as the JSON an [`AotRequest`] carries, typed by
/// the manifest; props bound to state are left out.
fn static_props(
    spec: &AotSpec,
    node: UINodeView<'_>,
) -> serde_json::Map<String, serde_json::Value> {
    let mut out = serde_json::Map::new();
    for (name, ty) in &spec.props {
        if *name == spec.source_prop || spec.file_prop.as_deref() == Some(name.as_str()) {
            continue;
        }
        if has_state_binding_key(node, name) {
            continue;
        }
        let Some(v) = node.component_props().get(name.as_str()) else { continue };
        let value = match ty.as_str() {
            "boolean" => serde_json::Value::Bool(super::element::literal_value_to_html_bool(&v)),
            "string" | "enum" | "image" => {
                serde_json::Value::String(super::element::literal_value_to_str(&v))
            }
            "number" | "integer" => {
                let json = aether_literal_json::literal_value_to_json(&v);
                match json {
                    serde_json::Value::String(s) => s
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .and_then(serde_json::Number::from_f64)
                        .map_or(serde_json::Value::Null, serde_json::Value::Number),
                    other => other,
                }
            }
            _ => match aether_literal_json::literal_value_to_json(&v) {
                serde_json::Value::String(s) => {
                    serde_json::from_str(&s).unwrap_or(serde_json::Value::String(s))
                }
                other => other,
            },
        };
        if !value.is_null() {
            out.insert(name.clone(), value);
        }
    }
    out
}

/// The tap action Tier-1 hit regions dispatch: each hit event's handler, merged
/// into one action that branches on `$event.kind` when several are present.
fn merge_hit_taps(
    spec: &AotSpec,
    taps: Vec<Option<layout_rust_proto::Action>>,
) -> Option<layout_rust_proto::Action> {
    let present: Vec<(usize, layout_rust_proto::Action)> =
        taps.into_iter().enumerate().filter_map(|(i, t)| t.map(|t| (i, t))).collect();
    let (mut base, rest) = match present.len() {
        0 => return None,
        _ => {
            let mut it = present.into_iter();
            let first = it.next()?;
            (first, it.collect::<Vec<_>>())
        }
    };
    base.1.set_trigger(TRIGGER_TAP);
    if rest.is_empty() {
        return Some(base.1);
    }
    // Every handler with a `kind` takes the events of that kind; the first
    // present handler takes the rest.
    let mut else_cmds: Vec<_> = base.1.commands().iter().map(|c| c.to_owned()).collect();
    for (idx, action) in rest.into_iter().rev() {
        let Some(kind) = spec.hit_events[idx].kind.clone() else { continue };
        let then_cmds: Vec<_> = action.commands().iter().map(|c| c.to_owned()).collect();
        let is_kind = crate::expr::lower::cel_binary(
            "_==_",
            ident_expr("$event.kind"),
            crate::expr::lower::cel_string(&kind),
        );
        else_cmds = vec![super::blocks::conditional_command(is_kind, then_cmds, else_cmds)];
    }
    base.1.commands_mut().clear();
    for cmd in else_cmds {
        base.1.commands_mut().push(cmd);
    }
    Some(base.1)
}

/// A package (manifest, compiler) the tests lower through instead of the
/// built-in ones, so they can prove no compiler step names a package. Global
/// rather than thread-local: compilation may run on a worker thread.
#[cfg(test)]
type TestPackage = Option<(serde_json::Value, &'static dyn NativeViewAot)>;
#[cfg(test)]
static TEST_PACKAGE: std::sync::Mutex<TestPackage> = std::sync::Mutex::new(None);
#[cfg(test)]
static TEST_PACKAGE_USER: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Lowers native views of the package `manifest` describes with `compiler`
/// until the returned guard drops (one test at a time).
#[cfg(test)]
pub(crate) fn with_test_package(
    manifest: serde_json::Value,
    compiler: &'static dyn NativeViewAot,
) -> impl Drop {
    struct Reset(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);
    impl Drop for Reset {
        fn drop(&mut self) {
            *TEST_PACKAGE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }
    let user = TEST_PACKAGE_USER.lock().unwrap_or_else(|e| e.into_inner());
    *TEST_PACKAGE.lock().unwrap_or_else(|e| e.into_inner()) = Some((manifest, compiler));
    Reset(user)
}

/// The `aot` spec and linked compiler of the package exporting `component`.
fn aot_for_component(component: &str) -> Option<(AotSpec, &'static dyn NativeViewAot)> {
    #[cfg(test)]
    {
        let pinned =
            TEST_PACKAGE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|(m, c)| {
                (m.get("component").and_then(|v| v.as_str()) == Some(component))
                    .then(|| (m.clone(), *c))
            });
        if let Some((manifest, compiler)) = pinned {
            return AotSpec::from_manifest(&manifest).map(|s| (s, compiler));
        }
    }
    let package = aether_native_view_registry::by_component(component)?;
    let spec = AotSpec::from_manifest(package.manifest())?;
    // A package whose compiler is not linked is drawn by its client runtime.
    let compiler = aether_native_view_aot_registry::lookup(&spec.package)?;
    Some((spec, compiler))
}

impl<'a> Lowerer<'a> {
    /// Lowers `node` (a native view of `component`) through its package's
    /// ahead-of-time compiler, when the package has one.
    pub(super) fn lower_native_view_aot(
        &mut self,
        elem: &'a JSXElement<'a>,
        node: &mut UINodeMut<'_>,
        component: &str,
    ) {
        if let Some((spec, compiler)) = aot_for_component(component) {
            self.lower_with_compiler(elem, node, &spec, compiler);
        }
    }

    fn lower_with_compiler(
        &mut self,
        elem: &'a JSXElement<'a>,
        node: &mut UINodeMut<'_>,
        spec: &AotSpec,
        compiler: &dyn NativeViewAot,
    ) {
        let policy = spec.client_runtime;
        let origin = match self.extract_aot_source(spec, elem, node) {
            Ok(v) => v,
            Err(()) => {
                init_source_fallback(node, &spec.component, "");
                return;
            }
        };
        self.fold_aot_inputs(spec, elem, node);

        let mut hit_handlers: Vec<bool> = vec![false; spec.hit_events.len()];
        let mut script_handler: Vec<bool> = vec![false; spec.hit_events.len()];
        for a in node.actions().iter() {
            if let Some(i) = spec.hit_event_index(a.trigger().to_str().unwrap_or("")) {
                hit_handlers[i] = true;
                script_handler[i] |= !is_plain_command_action(a);
            }
        }
        let handler_names: Vec<&str> = spec
            .hit_events
            .iter()
            .zip(&hit_handlers)
            .filter(|(_, on)| **on)
            .map(|(h, _)| h.event.as_str())
            .collect();

        let mut tier3: Option<String> = self.classify_tier3(spec, node.as_view(), origin.is_some());
        let present = hit_handlers.iter().filter(|h| **h).count();
        let any_script = script_handler.iter().any(|s| *s);
        let unmergeable = !spec.script_handlers_need_client && present > 1 && any_script;
        if tier3.is_none() && any_script && (spec.script_handlers_need_client || unmergeable) {
            let idx = if unmergeable {
                hit_handlers.iter().rposition(|h| *h)
            } else {
                script_handler.iter().position(|s| *s)
            };
            tier3 = idx.map(|i| spec.hit_events[i].event.clone());
        }

        let props = static_props(spec, node.as_view());
        let output = origin.as_ref().map(|o| {
            compiler.compile(&AotRequest {
                source: &o.code,
                props: &props,
                handlers: &handler_names,
            })
        });
        if let (Some(out), Some(o)) = (&output, &origin) {
            self.emit_aot_diagnostics(spec, out, o);
            if out.failed {
                init_source_fallback(node, &spec.component, &o.code);
                return;
            }
            if tier3.is_none() {
                tier3 = out.needs_client.clone();
            }
            if tier3.is_none()
                && present > 0
                && out.hits.len() > spec.max_hit_regions
                && policy != ClientRuntime::Disabled
            {
                tier3 =
                    hit_handlers.iter().position(|h| *h).map(|i| spec.hit_events[i].event.clone());
            }
        }

        if let Some(reason) = tier3 {
            let source = origin.as_ref().map_or("", |o| o.code.as_str()).to_string();
            if policy == ClientRuntime::Disabled {
                self.push_aot_error(
                    format!(
                        "`<{}>` ({reason}) needs the client runtime of `{}`, which does not ship one (`aot.client_runtime` is `\"disabled\"` in its manifest).",
                        spec.component, spec.package
                    ),
                    &format!(
                        "Without a client runtime, every `<{}>` must lower to a static `NodeType::Svg` at build time.",
                        spec.component
                    ),
                    "Use static source and props, and handlers that are plain state updates.",
                    elem.opening_element.span,
                );
                init_source_fallback(node, &spec.component, &source);
                return;
            }
            if let Some(o) = &origin {
                let mut lit = LiteralValue::new();
                lit.set_string_value(&o.code);
                node.component_props_mut().insert(spec.source_prop.as_str(), lit);
                if let Some(fp) = &spec.file_prop {
                    node.component_props_mut().remove(fp.as_str());
                }
            }
            if let Some(out) = output.filter(|o| o.drawn) {
                let has_fallback_child =
                    node.children().iter().any(|c| c.r#type() == NodeType::Fallback);
                if !has_fallback_child {
                    let (w, h, label, svg) = (out.width, out.height, out.label, out.svg);
                    self.emit(&mut super::tree::Parent::Node(node), |cx, fb| {
                        fb.set_type(NodeType::Fallback);
                        cx.emit(&mut super::tree::Parent::Node(fb), |cx2, svg_child| {
                            cx2.assign_next_node_id(svg_child);
                            svg_child.set_type(NodeType::Svg);
                            add_class_once(svg_child, CLASS_SVG);
                            svg_child.set_svg_element(svg);
                            svg_child.layout_style_mut().set_width(dp_val(w));
                            if w > 0.0 && h > 0.0 {
                                svg_child.layout_style_mut().set_aspect_ratio(w / h);
                            }
                            svg_child.layout_style_mut().set_max_width(pct_val(100.0));
                            svg_child.set_a11y_role("img");
                            svg_child.set_a11y_label(&label);
                        });
                        cx.assign_next_node_id(fb);
                    });
                }
            }
            return;
        }

        let (Some(out), Some(o)) = (output, origin) else {
            init_source_fallback(node, &spec.component, "");
            return;
        };
        if !out.drawn {
            init_source_fallback(node, &spec.component, &o.code);
            return;
        }
        let show_source = spec.source_toggle_prop.as_deref().is_some_and(|p| {
            node.component_props()
                .get(p)
                .is_some_and(|v| super::element::literal_value_to_html_bool(&v))
        });
        self.finish_tier1_svg(spec, node, &o.code, out, show_source);
    }

    /// Why `node` needs the client runtime before compiling, if it does.
    fn classify_tier3(
        &self,
        spec: &AotSpec,
        node: UINodeView<'_>,
        has_static_source: bool,
    ) -> Option<String> {
        if spec.client_runtime == ClientRuntime::Enabled {
            return Some("client_runtime".to_string());
        }
        if !has_static_source || has_state_binding_key(node, &spec.source_prop) {
            return Some(spec.source_prop.clone());
        }
        for p in &spec.client_only_props {
            let on = node
                .component_props()
                .get(p.as_str())
                .is_some_and(|v| super::element::literal_value_to_html_bool(&v));
            if on || has_state_binding_key(node, p) {
                return Some(p.clone());
            }
        }
        for (p, _) in &spec.props {
            if spec.file_prop.as_deref() == Some(p.as_str()) {
                continue;
            }
            if has_state_binding_key(node, p) {
                return Some(p.clone());
            }
        }
        node.actions()
            .iter()
            .find_map(|a| {
                let t = a.trigger().to_str().unwrap_or("");
                spec.client_only_events.iter().find(|e| e.as_str() == t)
            })
            .cloned()
    }

    /// Folds the manifest's `aot.inputs` from static JSX attributes into typed
    /// component props (dropping the state bindings the generic lowering made).
    fn fold_aot_inputs(
        &mut self,
        spec: &AotSpec,
        elem: &'a JSXElement<'a>,
        node: &mut UINodeMut<'_>,
    ) {
        for item in &elem.opening_element.attributes {
            let JSXAttributeItem::Attribute(attr) = item else { continue };
            let name = match &attr.name {
                JSXAttributeName::Identifier(id) => id.name.as_str(),
                JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
            };
            if !spec.inputs.iter().any(|i| i == name) {
                continue;
            }
            let mut lit = LiteralValue::new();
            match spec.prop_type(name) {
                "string" | "enum" | "image" => {
                    let Some(s) = self.resolve_aot_attr_string(attr) else { continue };
                    lit.set_string_value(&s);
                }
                "number" | "integer" => {
                    let Some(n) = self.resolve_aot_attr_json(attr).and_then(|v| match v {
                        serde_json::Value::Number(n) => n.as_f64(),
                        serde_json::Value::String(s) => {
                            s.trim().trim_end_matches("px").parse::<f64>().ok()
                        }
                        _ => None,
                    }) else {
                        continue;
                    };
                    if !n.is_finite() || n <= 0.0 {
                        continue;
                    }
                    lit.set_double_value(n);
                }
                "boolean" => {
                    let Some(serde_json::Value::Bool(b)) = self.resolve_aot_attr_json(attr) else {
                        continue;
                    };
                    lit.set_bool_value(b);
                }
                _ => {
                    let Some(v) = self.resolve_aot_attr_json(attr) else { continue };
                    let Ok(canon) = serde_json::to_string(&v) else { continue };
                    lit.set_string_value(&canon);
                }
            }
            remove_node_state_bindings_by_keys(node, &[name]);
            node.component_props_mut().insert(name, lit);
        }
    }

    fn resolve_static_aot_string(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        depth: usize,
    ) -> Option<String> {
        if depth == 0 {
            return None;
        }
        match expr.without_parentheses() {
            Expression::StringLiteral(s) => Some(s.value.to_string()),
            Expression::TemplateLiteral(tpl) => {
                let mut out = String::new();
                for (i, quasi) in tpl.quasis.iter().enumerate() {
                    out.push_str(
                        quasi
                            .value
                            .cooked
                            .as_ref()
                            .map_or(quasi.value.raw.as_str(), |c| c.as_str()),
                    );
                    if i < tpl.expressions.len() {
                        let sub =
                            self.resolve_static_aot_string(&tpl.expressions[i], view, depth - 1)?;
                        out.push_str(&sub);
                    }
                }
                Some(out)
            }
            Expression::BinaryExpression(bin) if bin.operator == BinaryOperator::Addition => {
                let lhs = self.resolve_static_aot_string(&bin.left, view, depth - 1)?;
                let rhs = self.resolve_static_aot_string(&bin.right, view, depth - 1)?;
                Some(format!("{lhs}{rhs}"))
            }
            Expression::Identifier(ident) => {
                if let Some(bound) = self.bound_in(ident.name.as_str(), view) {
                    return match bound.value {
                        BoundValue::String(s) => Some(s.to_owned()),
                        BoundValue::Number(n) => Some(n.to_string()),
                        BoundValue::Bool(b) => Some(b.to_string()),
                        BoundValue::Expression(inner) if !std::ptr::eq(inner, expr) => {
                            self.resolve_static_aot_string(inner, bound.view, depth - 1)
                        }
                        _ => None,
                    };
                }
                if self.is_callback_local(ident.name.as_str(), view) {
                    return None;
                }
                if let Some((body, Binding::ModuleValue { init: Some(init_expr) })) =
                    self.binding_named_within(ident.name.as_str(), view.body)
                {
                    let module_view = View { frame: None, body: Some(body) };
                    return self.resolve_static_aot_string(init_expr, module_view, depth - 1);
                }
                None
            }
            other => self.extract_static_expr_value_in(other, view).map(|c| c.into_owned()),
        }
    }

    fn resolve_static_aot_json(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        depth: usize,
    ) -> Option<serde_json::Value> {
        if depth == 0 {
            return None;
        }
        match expr.without_parentheses() {
            Expression::NullLiteral(_) => Some(serde_json::Value::Null),
            Expression::BooleanLiteral(b) => Some(serde_json::Value::Bool(b.value)),
            Expression::NumericLiteral(n) => {
                serde_json::Number::from_f64(n.value).map(serde_json::Value::Number)
            }
            Expression::UnaryExpression(u) if u.operator == UnaryOperator::UnaryNegation => {
                if let Expression::NumericLiteral(n) = u.argument.without_parentheses() {
                    serde_json::Number::from_f64(-n.value).map(serde_json::Value::Number)
                } else {
                    None
                }
            }
            Expression::StringLiteral(s) => Some(serde_json::Value::String(s.value.to_string())),
            Expression::ArrayExpression(arr) => {
                let mut out = Vec::with_capacity(arr.elements.len());
                for item in &arr.elements {
                    match item {
                        ArrayExpressionElement::SpreadElement(sp) => {
                            let inner =
                                self.resolve_static_aot_json(&sp.argument, view, depth - 1)?;
                            let serde_json::Value::Array(items) = inner else { return None };
                            out.extend(items);
                        }
                        ArrayExpressionElement::Elision(_) => return None,
                        _ => {
                            let el = item.as_expression()?;
                            out.push(self.resolve_static_aot_json(el, view, depth - 1)?);
                        }
                    }
                }
                Some(serde_json::Value::Array(out))
            }
            Expression::ObjectExpression(obj) => {
                let mut map = serde_json::Map::new();
                for prop in &obj.properties {
                    match prop {
                        ObjectPropertyKind::ObjectProperty(p) => {
                            let key = p.key.static_name()?.into_owned();
                            let val = self.resolve_static_aot_json(&p.value, view, depth - 1)?;
                            map.insert(key, val);
                        }
                        ObjectPropertyKind::SpreadProperty(sp) => {
                            let inner =
                                self.resolve_static_aot_json(&sp.argument, view, depth - 1)?;
                            let serde_json::Value::Object(entries) = inner else { return None };
                            map.extend(entries);
                        }
                    }
                }
                Some(serde_json::Value::Object(map))
            }
            Expression::TSAsExpression(ts_as) => {
                self.resolve_static_aot_json(&ts_as.expression, view, depth - 1)
            }
            Expression::TSSatisfiesExpression(ts_sat) => {
                self.resolve_static_aot_json(&ts_sat.expression, view, depth - 1)
            }
            Expression::Identifier(ident) => {
                if let Some(bound) = self.bound_in(ident.name.as_str(), view) {
                    return match bound.value {
                        BoundValue::String(s) => Some(serde_json::Value::String(s.to_owned())),
                        BoundValue::Number(n) => {
                            serde_json::Number::from_f64(n).map(serde_json::Value::Number)
                        }
                        BoundValue::Bool(b) => Some(serde_json::Value::Bool(b)),
                        BoundValue::Expression(inner) if !std::ptr::eq(inner, expr) => {
                            self.resolve_static_aot_json(inner, bound.view, depth - 1)
                        }
                        _ => None,
                    };
                }
                if self.is_callback_local(ident.name.as_str(), view) {
                    return None;
                }
                if let Some((body, Binding::ModuleValue { init: Some(init_expr) })) =
                    self.binding_named_within(ident.name.as_str(), view.body)
                {
                    let module_view = View { frame: None, body: Some(body) };
                    return self.resolve_static_aot_json(init_expr, module_view, depth - 1);
                }
                None
            }
            other => {
                let s = self.resolve_static_aot_string(other, view, depth - 1)?;
                Some(serde_json::Value::String(s))
            }
        }
    }

    fn resolve_aot_attr_string(&self, attr: &'a JSXAttribute<'a>) -> Option<String> {
        match &attr.value {
            Some(JSXAttributeValue::StringLiteral(s)) => Some(s.value.to_string()),
            Some(JSXAttributeValue::ExpressionContainer(c)) => {
                let expr = c.expression.as_expression()?;
                self.resolve_static_aot_string(expr, self.scope.view, 8)
            }
            _ => None,
        }
    }

    fn resolve_aot_attr_json(&self, attr: &'a JSXAttribute<'a>) -> Option<serde_json::Value> {
        match &attr.value {
            Some(JSXAttributeValue::StringLiteral(s)) => {
                serde_json::from_str::<serde_json::Value>(s.value.as_str())
                    .ok()
                    .or_else(|| Some(serde_json::Value::String(s.value.to_string())))
            }
            Some(JSXAttributeValue::ExpressionContainer(c)) => {
                let expr = c.expression.as_expression()?;
                let v = self.resolve_static_aot_json(expr, self.scope.view, 8)?;
                if let serde_json::Value::String(ref raw) = v {
                    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(raw) {
                        return Some(parsed);
                    }
                }
                Some(v)
            }
            // A bare attribute (`<X editable />`) is `true`.
            None => Some(serde_json::Value::Bool(true)),
            _ => None,
        }
    }

    fn push_aot_error(&mut self, message: String, explanation: &str, fix: &str, raw_span: Span) {
        let span = self.resolve_source_span(
            raw_span.start as usize,
            raw_span.end.saturating_sub(raw_span.start) as usize,
        );
        self.sink.push(
            AetherDiagnostic::error_code(
                DiagnosticCode::NativeViewSourceError,
                message,
                self.walk.file_path.to_string_lossy().to_string(),
            )
            .with_span(span)
            .with_explanation(explanation)
            .with_suggested_fix(fix),
        );
    }

    fn emit_aot_diagnostics(
        &mut self,
        spec: &AotSpec,
        out: &aether_native_view_aot_registry::AotOutput,
        origin: &SourceOrigin,
    ) {
        for d in &out.diagnostics {
            if d.severity == AotSeverity::Info {
                continue;
            }
            let code = if d.unsupported {
                DiagnosticCode::UnsupportedNativeViewFeature
            } else {
                DiagnosticCode::NativeViewSourceError
            };
            let line = d.line.max(1) as usize;
            let span = if origin.is_external_file {
                let snippet =
                    origin.code.lines().nth(line.saturating_sub(1)).unwrap_or("").to_string();
                SourceSpan { line, column: d.column.max(1) as usize, offset: 0, length: 1, snippet }
            } else {
                let base = self.resolve_source_span(
                    origin.attr_span.start as usize,
                    origin.attr_span.end.saturating_sub(origin.attr_span.start) as usize,
                );
                let line = if d.line > 1 {
                    origin.jsx_line_offset.saturating_add((d.line - 1) as usize)
                } else {
                    base.line
                };
                SourceSpan { line, ..base }
            };
            let mut diag = if d.severity == AotSeverity::Error {
                AetherDiagnostic::error_code(code, d.message.clone(), origin.diag_file.clone())
            } else {
                AetherDiagnostic::warning_code(code, d.message.clone(), origin.diag_file.clone())
            }
            .with_span(span)
            .with_explanation(format!(
                "`{}`'s ahead-of-time compiler reported `{}` while validating `<{}>`.",
                spec.package, d.code, spec.component
            ));
            if let Some(ref fix) = d.suggested_fix {
                diag = diag.with_suggested_fix(fix.clone());
            }
            self.sink.push(diag);
        }
    }

    /// The view's source: its inline prop, or the checked-in file its file prop
    /// names (inside the source root). `Err` after reporting a problem.
    fn extract_aot_source(
        &mut self,
        spec: &AotSpec,
        elem: &'a JSXElement<'a>,
        node: &mut UINodeMut<'_>,
    ) -> Result<Option<SourceOrigin>, ()> {
        let mut code_attr: Option<&'a JSXAttribute<'a>> = None;
        let mut src_attr: Option<&'a JSXAttribute<'a>> = None;
        for item in &elem.opening_element.attributes {
            let JSXAttributeItem::Attribute(attr) = item else { continue };
            let name = match &attr.name {
                JSXAttributeName::Identifier(id) => id.name.as_str(),
                JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
            };
            if name == spec.source_prop {
                code_attr = Some(attr);
            } else if spec.file_prop.as_deref() == Some(name) {
                src_attr = Some(attr);
            }
        }
        let c = spec.component.clone();
        let code_name = spec.source_prop.clone();
        let file_kind = spec.file_kind();

        if let (Some(c_attr), Some(_)) = (code_attr, src_attr) {
            let src_name = spec.file_prop.clone().unwrap_or_default();
            self.push_aot_error(
                format!("`{code_name}` and `{src_name}` on `<{c}>` are mutually exclusive."),
                &format!(
                    "Pass inline source via `{code_name}` or a checked-in {file_kind} via `{src_name}`, not both."
                ),
                &format!("Remove either `{code_name}` or `{src_name}` from `<{c}>`."),
                c_attr.span,
            );
            return Err(());
        }

        if let (Some(s_attr), Some(src_name)) = (src_attr, spec.file_prop.clone()) {
            remove_node_state_bindings_by_keys(node, &[src_name.as_str(), "url"]);
            node.component_props_mut().remove(src_name.as_str());
            node.set_url("");
            let Some(src_rel) = self.resolve_aot_attr_string(s_attr) else {
                self.push_aot_error(
                    format!("`<{c} {src_name}={{...}}>` requires a static file path inside `src/`."),
                    &format!(
                        "`{src_name}` loads a checked-in {file_kind} at build time. Runtime source belongs in `{code_name}={{...}}`."
                    ),
                    &format!(
                        "Pass a string literal path, or bind runtime source via `{code_name}={{...}}`."
                    ),
                    s_attr.span,
                );
                return Err(());
            };
            let trimmed_rel = src_rel.trim();
            if trimmed_rel.starts_with("http://")
                || trimmed_rel.starts_with("https://")
                || trimmed_rel.starts_with("data:")
            {
                self.push_aot_error(
                    format!("`<{c} {src_name}=\"{trimmed_rel}\">` cannot load remote or data URLs."),
                    &format!(
                        "`{src_name}` reads a checked-in {file_kind} from the project's `src/` directory at build time."
                    ),
                    &format!(
                        "Check the file into `src/`, or pass the source via `{code_name}={{...}}`."
                    ),
                    s_attr.span,
                );
                return Err(());
            }
            let base_dir = self.walk.file_path.parent().unwrap_or(self.graph.import_root.as_path());
            let resolved = normalize_lexically(&base_dir.join(trimmed_rel));
            let span = self.resolve_source_span(
                s_attr.span.start as usize,
                s_attr.span.end.saturating_sub(s_attr.span.start) as usize,
            );
            if !is_within(&resolved, &self.graph.import_root) {
                self.sink.push(
                    AetherDiagnostic::error_code(
                        DiagnosticCode::ImportOutsideSourceRoot,
                        format!(
                            "`<{c}>` source '{}' resolves to '{}', outside the source root {}.",
                            trimmed_rel,
                            resolved.display(),
                            self.describe_import_root()
                        ),
                        self.walk.file_path.to_string_lossy().to_string(),
                    )
                    .with_span(span)
                    .with_explanation(format!(
                        "A {file_kind} loaded via `<{c} {src_name}>` must reside inside the compiler's `src/` root."
                    ))
                    .with_suggested_fix("Move the file inside `src/` and reference it with a relative path."),
                );
                return Err(());
            }
            return match self.graph.resolver.read_to_string(&resolved) {
                Ok(code) => Ok(Some(SourceOrigin {
                    code,
                    diag_file: resolved.to_string_lossy().to_string(),
                    is_external_file: true,
                    jsx_line_offset: 1,
                    attr_span: s_attr.span,
                })),
                Err(err) => {
                    self.sink.push(
                        AetherDiagnostic::error_code(
                            DiagnosticCode::ModuleNotFound,
                            format!(
                                "`<{c}>` source '{}' could not be read ('{}': {}).",
                                trimmed_rel,
                                resolved.display(),
                                err
                            ),
                            self.walk.file_path.to_string_lossy().to_string(),
                        )
                        .with_span(span)
                        .with_explanation(format!(
                            "`<{c} {src_name}>` reads a checked-in {file_kind} at compile time."
                        ))
                        .with_suggested_fix("Fix the relative path or create the file on disk."),
                    );
                    Err(())
                }
            };
        }

        if let Some(c_attr) = code_attr {
            if let Some(code) = self.resolve_aot_attr_string(c_attr) {
                remove_node_state_bindings_by_keys(node, &[code_name.as_str()]);
                let mut lit = LiteralValue::new();
                lit.set_string_value(&code);
                node.component_props_mut().insert(code_name.as_str(), lit);
                let val_span = c_attr.value.as_ref().map_or(c_attr.span, GetSpan::span);
                let resolved_span = self.resolve_source_span(val_span.start as usize, 1);
                return Ok(Some(SourceOrigin {
                    code,
                    diag_file: self.walk.file_path.to_string_lossy().to_string(),
                    is_external_file: false,
                    jsx_line_offset: resolved_span.line.max(1),
                    attr_span: c_attr.span,
                }));
            }
        }
        Ok(None)
    }

    /// Rewrites `node` in place into the compiled `NodeType::Svg` (0 client JS),
    /// or with `show_source` a card toggling between it and its source.
    fn finish_tier1_svg(
        &mut self,
        spec: &AotSpec,
        node: &mut UINodeMut<'_>,
        raw_source: &str,
        out: aether_native_view_aot_registry::AotOutput,
        show_source: bool,
    ) {
        let aether_native_view_aot_registry::AotOutput {
            svg: mut compiled_svg,
            hits,
            width,
            height,
            label,
            ..
        } = out;
        node.set_custom_type("");
        node.component_props_mut().clear();
        node.children_mut().clear();

        let mut rewritten_actions = Vec::new();
        let mut taps: Vec<Option<layout_rust_proto::Action>> =
            (0..spec.hit_events.len()).map(|_| None).collect();
        for act in node.actions().iter() {
            let trig = act.trigger().to_str().unwrap_or("");
            if let Some(i) = spec.hit_event_index(trig) {
                if taps[i].is_none() {
                    taps[i] = Some(act.to_owned());
                }
                continue;
            }
            // The package's other events never fire without its client runtime.
            if spec.events.iter().any(|e| e == trig) {
                continue;
            }
            rewritten_actions.push(act.to_owned());
        }
        if let Some(tap) = merge_hit_taps(spec, taps) {
            rewritten_actions.push(tap);
        }
        node.actions_mut().clear();

        let has_tap =
            rewritten_actions.iter().any(|a| a.trigger().as_bytes() == TRIGGER_TAP.as_bytes());
        let interactive = has_tap && !hits.is_empty();
        if interactive {
            let mut svg_mut = compiled_svg.as_mut();
            let mut regions = svg_mut.hit_regions_mut();
            for h in hits {
                regions.push(h);
            }
        }

        let existing_label = node.a11y_label().to_str().unwrap_or("").to_string();
        let final_label = if existing_label.is_empty() { label } else { existing_label };
        let final_role = if interactive { "group" } else { "img" };

        if !show_source {
            node.set_type(NodeType::Svg);
            add_class_once(node, CLASS_SVG);
            node.set_svg_element(compiled_svg);
            for act in rewritten_actions {
                node.actions_mut().push(act);
            }
            if !node.layout_style().has_width() {
                node.layout_style_mut().set_width(dp_val(width));
            }
            if !node.layout_style().has_height()
                && node.layout_style().aspect_ratio() == 0.0
                && width > 0.0
                && height > 0.0
            {
                node.layout_style_mut().set_aspect_ratio(width / height);
            }
            if !node.layout_style().has_max_width() {
                node.layout_style_mut().set_max_width(pct_val(100.0));
            }
            if node.a11y_role().is_empty() {
                node.set_a11y_role(final_role);
            }
            node.set_a11y_label(&final_label);
            return;
        }

        let base_id = node.id().to_str().unwrap_or("nv").to_string();
        let state_key = format!("{SOURCE_STATE_PREFIX}{}", sanitize_state_suffix(&base_id));
        self.state.initial.insert(state_key.clone(), serde_json::Value::Bool(false));

        node.set_type(NodeType::Stack);
        node.layout_style_mut().set_direction(StackDirection::Vertical);
        if !node.layout_style().has_gap() {
            node.layout_style_mut().set_gap(dp_val(8.0));
        }
        add_class_once(node, CLASS_CARD);

        self.emit(&mut super::tree::Parent::Node(node), |cx, bar| {
            cx.assign_next_node_id(bar);
            bar.set_type(NodeType::Stack);
            bar.layout_style_mut().set_direction(StackDirection::Horizontal);
            bar.layout_style_mut().set_gap(dp_val(8.0));
            bar.set_a11y_role("tablist");
            for (tab_label, target_val) in [("Diagram", false), ("Source", true)] {
                cx.emit(&mut super::tree::Parent::Node(bar), |cx_btn, btn| {
                    cx_btn.assign_next_node_id(btn);
                    btn.set_type(NodeType::Button);
                    btn.set_text_value(tab_label);
                    add_class_once(btn, CLASS_BUTTON);
                    add_class_once(btn, CLASS_BUTTON_OUTLINE);
                    let mut actions = btn.actions_mut();
                    let mut act = actions.push_default();
                    act.set_trigger(TRIGGER_TAP);
                    let mut cmds = act.commands_mut();
                    let mut cmd = cmds.push_default();
                    cmd.set_type(CommandType::SetState);
                    cmd.set_state_params_mut().set_key(&state_key);
                    cmd.set_state_params_mut().value_mut().set_bool_value(target_val);
                });
            }
        });

        self.emit(&mut super::tree::Parent::Node(node), |cx, svg_child| {
            cx.assign_next_node_id(svg_child);
            svg_child.set_type(NodeType::Svg);
            add_class_once(svg_child, CLASS_SVG);
            svg_child.set_svg_element(compiled_svg);
            for act in rewritten_actions {
                svg_child.actions_mut().push(act);
            }
            svg_child.layout_style_mut().set_width(dp_val(width));
            if width > 0.0 && height > 0.0 {
                svg_child.layout_style_mut().set_aspect_ratio(width / height);
            }
            svg_child.layout_style_mut().set_max_width(pct_val(100.0));
            svg_child.set_a11y_role(final_role);
            svg_child.set_a11y_label(&final_label);
            super::element::guard_node(svg_child, cel_not(ident_expr(&state_key)));
        });

        let trimmed_raw = raw_source.trim().to_string();
        let component = spec.component.clone();
        self.emit(&mut super::tree::Parent::Node(node), |cx, pre_child| {
            cx.assign_next_node_id(pre_child);
            init_source_fallback(pre_child, &component, &trimmed_raw);
            super::element::guard_node(pre_child, ident_expr(&state_key));
        });
    }
}

#[cfg(test)]
mod spec_tests {
    use super::*;

    #[test]
    fn parses_an_aot_block_and_maps_triggers_to_hit_events() {
        let manifest = serde_json::json!({
            "name": "@acme/graph",
            "component": "Graph",
            "props": {"code": {"type": "string"}, "rtl": {"type": "boolean"}},
            "events": {"onPick": {}, "onLink": {}, "onReady": {}},
            "aot": {
                "source": {"prop": "code", "file_prop": "src", "extensions": [".g"]},
                "client_only_props": ["live"],
                "hit_events": [{"event": "onPick"}, {"event": "onLink", "kind": "link"}],
                "script_handlers": "client",
                "max_hit_regions": 7,
                "client_runtime": "disabled"
            }
        });
        let spec = AotSpec::from_manifest(&manifest).expect("aot block");
        assert_eq!(spec.component, "Graph");
        assert_eq!(spec.file_prop.as_deref(), Some("src"));
        assert_eq!(spec.file_kind(), "`.g` file");
        assert!(spec.script_handlers_need_client);
        assert_eq!(spec.max_hit_regions, 7);
        assert_eq!(spec.client_runtime, ClientRuntime::Disabled);
        assert_eq!(spec.hit_event_index("onPick"), Some(0));
        assert_eq!(spec.hit_event_index(TRIGGER_TAP), Some(0));
        assert_eq!(spec.hit_event_index("onLink"), Some(1));
        assert_eq!(spec.hit_event_index("onReady"), None);
        assert_eq!(spec.prop_type("rtl"), "boolean");
        assert_eq!(spec.prop_type("missing"), "any");

        let bare = serde_json::json!({"name": "@acme/x", "component": "X", "aot": {}});
        let spec = AotSpec::from_manifest(&bare).unwrap();
        assert_eq!(spec.source_prop, "code");
        assert_eq!(spec.max_hit_regions, DEFAULT_MAX_HIT_REGIONS);
        assert_eq!(spec.client_runtime, ClientRuntime::Auto);
        assert!(AotSpec::from_manifest(&serde_json::json!({"name": "@a/b"})).is_none());
    }
}

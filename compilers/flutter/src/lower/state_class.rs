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

//! Pairs `StatefulWidget` and `State<T>` classes (`StateClassLowerer`),
//! extracting reactive state fields, `@SessionState`, `@PersistentState`,
//! `@Experiment`, `@QueryResource`, `@EntityResource`, `@EntitySetResource`,
//! `FocusNode` refs, helper methods, and computed getters.

use crate::ast::{
    ClassDecl, ClassKind, DartFile, FieldDecl, GetterDecl, MethodDecl, StateFieldKind,
};
use crate::expr::lower_dart_expr;
use crate::parser::split_top_level_param_strings;
use crate::workspace::DartWorkspace;
use std::collections::BTreeMap;

/// Context mapping `State<T>` fields to collision-safe TSX setters, declared types,
/// named-parameter helper methods, and `CustomPainter` class declarations.
#[derive(Clone, Debug, Default)]
pub struct SetterContext {
    /// Maps state field name -> TSX setter identifier (`setCount` or `__set_rate`).
    pub setters: BTreeMap<String, String>,
    /// Maps state field name -> declared Dart type (`List<...>`, `Set<...>`, `Map<...>`, etc.).
    pub field_types: BTreeMap<String, String>,
    /// Maps `State<T>` method name -> `(param_name, default_val)` when declared with `{...}`.
    pub named_param_methods: BTreeMap<String, Vec<(String, Option<String>)>>,
    /// Maps `CustomPainter` class name -> `ClassDecl` across entry file and workspace modules.
    pub custom_painters: BTreeMap<String, ClassDecl>,
    /// `initState` scroll listeners the renderer replaces with scroll-linked state.
    pub scroll_links: Vec<super::scroll_link::ScrollListener>,
    /// State fields an `onScaleUpdate` assigns Flutter's radians rotation: each is derived from a
    /// degrees key the rotation writes (§31.4).
    pub radian_rotations: std::collections::BTreeSet<String>,
}

impl SetterContext {
    /// Builds a [`SetterContext`] for `model`, avoiding collisions between generated
    /// `useState` setters and user-declared methods/getters/fields (e.g. `rate` + `setRate`).
    pub fn from_model(
        model: &StateClassModel,
        file: Option<&DartFile>,
        ws: Option<&DartWorkspace>,
    ) -> Self {
        let mut ctx = Self::default();
        for prop in &model.props {
            ctx.field_types.insert(prop.name.clone(), prop.ty.clone());
        }
        for field in &model.state_fields {
            ctx.field_types.insert(field.name.clone(), field.ty.clone());
            if matches!(
                field.kind,
                StateFieldKind::LocalState
                    | StateFieldKind::SessionState { .. }
                    | StateFieldKind::PersistentState { .. }
            ) {
                let candidate = format!("set{}", capitalize(&field.name));
                let collides = model.methods.iter().any(|m| m.name == candidate)
                    || model.getters.iter().any(|g| g.name == candidate)
                    || model.state_fields.iter().any(|f| f.name == candidate);
                let setter = if collides { format!("__set_{}", field.name) } else { candidate };
                ctx.setters.insert(field.name.clone(), setter);
            }
        }

        if let Some(init) = model.methods.iter().find(|m| m.name == "initState") {
            ctx.scroll_links = super::scroll_link::scroll_listeners(init.body_source.as_str());
        }
        for method in &model.methods {
            for cb in super::gestures::scale_update_callbacks(method.body_source.as_str()) {
                if let Some((state, _, _, true)) = super::gestures::rotation_target(&cb) {
                    ctx.radian_rotations.insert(state);
                }
            }
        }
        for method in &model.methods {
            if matches!(method.name.as_str(), "build" | "createState" | "initState" | "dispose")
                || method.root_ui.is_some()
            {
                continue;
            }
            if method.params_source.contains('{') {
                let parsed = parse_named_method_params(&method.params_source);
                if !parsed.is_empty() {
                    ctx.named_param_methods.insert(method.name.clone(), parsed);
                }
            }
        }

        if let Some(f) = file {
            for cls in &f.classes {
                if cls.kind == ClassKind::CustomPainter {
                    ctx.custom_painters.insert(cls.name.clone(), cls.clone());
                }
            }
        }
        if let Some(w) = ws {
            for mod_file in w.modules.values() {
                for cls in &mod_file.classes {
                    if cls.kind == ClassKind::CustomPainter
                        && !ctx.custom_painters.contains_key(&cls.name)
                    {
                        ctx.custom_painters.insert(cls.name.clone(), cls.clone());
                    }
                }
            }
        }

        ctx
    }

    pub fn setter_for(&self, field_name: &str) -> Option<&str> {
        self.setters.get(field_name).map(String::as_str)
    }

    /// The scroll view id for a `controller:` argument that names a linked `ScrollController`.
    pub fn scroll_view_id(&self, controller: &str) -> Option<&str> {
        self.scroll_links.iter().find(|l| l.controller == controller).map(|l| l.view_id())
    }
}

fn parse_named_method_params(params_source: &str) -> Vec<(String, Option<String>)> {
    let trimmed = params_source.trim();
    let inner = trimmed.strip_prefix('(').and_then(|s| s.strip_suffix(')')).unwrap_or(trimmed);
    let Some(brace_idx) = inner.find('{') else {
        return Vec::new();
    };
    let named_part = inner[brace_idx + 1..].trim().trim_end_matches('}').trim();
    let mut out = Vec::new();
    for raw_p in split_top_level_param_strings(named_part) {
        let clean = raw_p.trim();
        if clean.is_empty() {
            continue;
        }
        let (decl_part, def_val) = if let Some((lhs, rhs)) = clean.split_once('=') {
            (lhs.trim(), Some(rhs.trim().to_string()))
        } else {
            (clean, None)
        };
        let without_req = decl_part.strip_prefix("required ").map(str::trim).unwrap_or(decl_part);
        if let Some(name) = without_req.split_whitespace().last() {
            let name = name.strip_prefix("this.").unwrap_or(name);
            if !name.is_empty() {
                out.push((name.to_string(), def_val));
            }
        }
    }
    out
}

/// Lowered representation of a Flutter screen's widget + state class pair.
#[derive(Clone, Debug, Default)]
pub struct StateClassModel {
    pub widget_class_name: String,
    pub state_class_name: Option<String>,
    pub props: Vec<FieldDecl>,
    pub state_fields: Vec<FieldDecl>,
    pub getters: Vec<GetterDecl>,
    pub methods: Vec<MethodDecl>,
}

/// Extracts the primary screen [`StateClassModel`] from a parsed [`DartFile`].
pub fn extract_state_class_model(file: &DartFile) -> StateClassModel {
    let mut model = StateClassModel::default();

    if let Some(stateful) = file.classes.iter().find(|c| c.kind == ClassKind::StatefulWidget) {
        model.widget_class_name = stateful.name.clone();
        model.props = stateful.fields.iter().filter(|f| !f.is_static_const).cloned().collect();

        if let Some(state_cls) = file.classes.iter().find(|c| {
            c.kind == ClassKind::StateClass
                && (c.state_widget_target.as_deref() == Some(stateful.name.as_str())
                    || c.name.contains(&stateful.name))
        }) {
            model.state_class_name = Some(state_cls.name.clone());
            model.state_fields =
                state_cls.fields.iter().filter(|f| !f.is_static_const).cloned().collect();
            model.getters = state_cls.getters.clone();
            model.methods = state_cls.methods.clone();
        }
        return model;
    }

    if let Some(stateless) = file
        .classes
        .iter()
        .find(|c| {
            c.kind == ClassKind::StatelessWidget
                && (c.name == "EvalComponent" || c.name.ends_with("Screen"))
        })
        .or_else(|| {
            file.classes
                .iter()
                .find(|c| c.kind == ClassKind::StatelessWidget && !c.name.starts_with('_'))
        })
        .or_else(|| file.classes.iter().rfind(|c| c.kind == ClassKind::StatelessWidget))
    {
        model.widget_class_name = stateless.name.clone();
        model.props = stateless.fields.iter().filter(|f| !f.is_static_const).cloned().collect();
        model.getters = stateless.getters.clone();
        model.methods = stateless.methods.clone();
    }

    model
}

/// Emits React/Aether JSX hook declarations corresponding to the extracted `State<T>` fields.
pub fn emit_state_hooks_tsx(model: &StateClassModel, setter_ctx: &SetterContext) -> Vec<String> {
    let mut lines = Vec::new();
    for field in &model.state_fields {
        let setter = setter_ctx
            .setter_for(&field.name)
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("set{}", capitalize(&field.name)));
        let init = normalize_dart_initializer(
            field.initial_value.as_ref().map(|v| v.as_str()).unwrap_or("null"),
            &field.ty,
        );
        // `final _player = VideoViewController();` (`package:aether_flutter/media.dart`):
        // playback control of the `VideoView(controller: _player)` / `AudioView` it is
        // passed to, whose id is the field's name (see `idioms.rs`).
        let init_call =
            field.initial_value.as_ref().and_then(|v| v.expr().without_const().call_ident());
        for (ctor, hook) in
            [("VideoViewController", "useVideo"), ("AudioViewController", "useAudio")]
        {
            if init_call == Some(ctor) {
                lines.push(format!(
                    "  const {} = {hook}('{}');",
                    field.name,
                    field.name.trim_start_matches('_')
                ));
            }
        }
        if matches!(init_call, Some("VideoViewController" | "AudioViewController")) {
            continue;
        }
        if setter_ctx.scroll_view_id(&field.name).is_some() {
            continue;
        }
        if let Some(link) = setter_ctx.scroll_links.iter().find(|l| l.field == field.name) {
            lines.push(link.hook_line());
            continue;
        }
        if setter_ctx.radian_rotations.contains(&field.name) {
            // The rotation key holds degrees; the field keeps Flutter's radians (§31.4).
            let key = super::gestures::degrees_key(&field.name);
            let setter = super::gestures::degrees_setter(&key);
            let deg = init
                .trim()
                .parse::<f64>()
                .map(|v| format!("{}", v.to_degrees()))
                .unwrap_or_else(|_| format!("({init}) * 180 / Math.PI"));
            lines.push(format!("  const [{key}, {setter}] = useState({deg});"));
            lines.push(format!("  const {} = {key} * Math.PI / 180;", field.name));
            continue;
        }
        match &field.kind {
            StateFieldKind::LocalState => {
                lines.push(format!("  const [{}, {setter}] = useState({init});", field.name));
            }
            StateFieldKind::RefField => {
                lines.push(format!("  const {} = useRef<HTMLInputElement>(null);", field.name));
            }
            StateFieldKind::SessionState { key } => {
                if key.is_empty() {
                    lines.push(format!("  const [{}, {setter}] = useSession({init});", field.name));
                } else {
                    lines.push(format!(
                        "  const [{}, {setter}] = useSessionState('{key}', {init});",
                        field.name
                    ));
                }
            }
            StateFieldKind::PersistentState { key } => {
                if key.is_empty() {
                    lines.push(format!("  const [{}, {setter}] = useStorage({init});", field.name));
                } else {
                    lines.push(format!(
                        "  const [{}, {setter}] = usePersistentState('{key}', {init});",
                        field.name
                    ));
                }
            }
            StateFieldKind::Experiment { flag } => {
                lines.push(format!("  const {} = useExperiment('{flag}');", field.name));
            }
            StateFieldKind::QueryResource { id, url, .. } => {
                lines.push(format!("  const {} = useQuery('{id}', '{url}');", field.name));
            }
            StateFieldKind::EntityResource { entity_type, key, key_getter, updater, remover } => {
                // `keyGetter: 'productId'` reads the key from a getter, inlined because the
                // hooks are emitted before the getters' `const`s; a field is read directly.
                let getter_key = key_getter.as_ref().map(|name| {
                    model
                        .getters
                        .iter()
                        .find(|g| &g.name == name)
                        .map(|g| format!("({})", crate::expr::lower_dart_code(&g.expr_source)))
                        .unwrap_or_else(|| name.clone())
                });
                let key_tsx = getter_key.clone().unwrap_or_else(|| lower_dart_expr(key));
                if let Some(upd) = updater {
                    if let Some(rem) = remover {
                        lines.push(format!(
                            "  const [{}, {upd}, {rem}] = useEntity('{entity_type}', {key_tsx});",
                            field.name
                        ));
                    } else {
                        lines.push(format!(
                            "  const [{}, {upd}] = useEntity('{entity_type}', {key_tsx});",
                            field.name
                        ));
                    }
                } else if getter_key.is_some()
                    || key.contains('\'')
                    || key.contains('?')
                    || key.contains(':')
                {
                    lines.push(format!(
                        "  const {} = useEntity('{entity_type}', {key_tsx});",
                        field.name
                    ));
                } else {
                    lines.push(format!(
                        "  const {} = useEntity('{entity_type}', `{key}`);",
                        field.name
                    ));
                }
            }
            StateFieldKind::EntitySetResource {
                id,
                url,
                entity_type,
                stale_time_ms,
                destructured_status,
                ..
            } => {
                let url_expr = if url.contains('?') || url.contains(':') || url.contains('\'') {
                    lower_dart_expr(url)
                } else {
                    format!("'{url}'")
                };
                if *destructured_status {
                    let stale_part =
                        stale_time_ms.map(|s| format!(", staleTimeMs: {s}")).unwrap_or_default();
                    if field.name.starts_with('_') {
                        lines.push(format!(
                            "  useEntitySet('{id}', {{ fetchUrl: {url_expr}, entityType: '{entity_type}'{stale_part} }});"
                        ));
                    } else {
                        lines.push(format!(
                            "  const [{}, {{loading, error, refetch}}] = useEntitySet('{id}', {{ fetchUrl: {url_expr}, entityType: '{entity_type}'{stale_part} }});",
                            field.name
                        ));
                    }
                } else {
                    lines.push(format!(
                        "  const {} = useEntitySet('{id}', `{url}`, {{ entityType: '{entity_type}' }});",
                        field.name
                    ));
                }
            }
            StateFieldKind::PropField => {}
        }
    }
    for getter in &model.getters {
        let expr = crate::expr::lower_dart_code(&getter.expr_source);
        lines.push(format!("  const {} = {expr};", getter.name));
    }
    lines
}

pub fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn normalize_dart_initializer(raw: &str, field_ty: &str) -> String {
    let trimmed = raw.trim().trim_start_matches("const ").trim();
    if trimmed.is_empty() {
        return "null".to_string();
    }
    if field_ty.trim().starts_with("Set") && (trimmed == "{}" || trimmed.ends_with(">{}")) {
        return "[]".to_string();
    }
    lower_dart_expr(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::DartDiagnosticSink;
    use crate::parser::parse_source_file;
    use crate::syntax::SourceFile;

    #[test]
    fn pairs_stateful_widget_with_state_class_and_extracts_hooks() {
        let src = r#"
import 'package:flutter/material.dart';
class MyCounter extends StatefulWidget {
  const MyCounter({super.key});
  @override
  State<MyCounter> createState() => _MyCounterState();
}
class _MyCounterState extends State<MyCounter> {
  int count = 42;
  @SessionState('draft_key')
  String draft = 'hello';
  int get doubled => count * 2;
  @override
  Widget build(BuildContext context) => const Text('hi');
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let file = parse_source_file(&SourceFile::new(src), "test.dart", &mut sink);
        let model = extract_state_class_model(&file);
        assert_eq!(model.widget_class_name, "MyCounter");
        assert_eq!(model.state_class_name.as_deref(), Some("_MyCounterState"));
        assert_eq!(model.state_fields.len(), 2);
        assert_eq!(model.getters.len(), 1);
        let setter_ctx = SetterContext::from_model(&model, Some(&file), None);
        let hooks = emit_state_hooks_tsx(&model, &setter_ctx);
        assert_eq!(hooks[0], "  const [count, setCount] = useState(42);");
        assert_eq!(hooks[1], "  const [draft, setDraft] = useSessionState('draft_key', 'hello');");
        assert_eq!(hooks[2], "  const doubled = count * 2;");
    }

    #[test]
    fn avoids_setter_collision_with_user_defined_set_method() {
        let src = r#"
import 'package:flutter/material.dart';
class MyRate extends StatefulWidget {
  const MyRate({super.key});
  @override
  State<MyRate> createState() => _MyRateState();
}
class _MyRateState extends State<MyRate> {
  int rate = 1;
  void setRate(int next) { setState(() { rate = next; }); }
  @override
  Widget build(BuildContext context) => Text('$rate');
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let file = parse_source_file(&SourceFile::new(src), "test.dart", &mut sink);
        let model = extract_state_class_model(&file);
        let setter_ctx = SetterContext::from_model(&model, Some(&file), None);
        assert_eq!(setter_ctx.setter_for("rate"), Some("__set_rate"));
        let hooks = emit_state_hooks_tsx(&model, &setter_ctx);
        assert_eq!(hooks[0], "  const [rate, __set_rate] = useState(1);");
    }

    #[test]
    fn entity_key_getter_inlines_the_getter_expression() {
        let src = r#"
import 'package:flutter/material.dart';
class Detail extends StatefulWidget {
  const Detail({super.key});
  @override
  State<Detail> createState() => _DetailState();
}
class _DetailState extends State<Detail> {
  String selectedId = '';
  @Entity('product', keyGetter: 'productId')
  Map<String, dynamic> product = {};
  @Entity('owner', keyGetter: 'ownerId', updater: 'updateOwner')
  Map<String, dynamic> owner = {};
  String ownerId = 'u1';
  String get productId => selectedId.isNotEmpty ? selectedId : 'item_1';
  @override
  Widget build(BuildContext context) => const Text('hi');
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let file = parse_source_file(&SourceFile::new(src), "test.dart", &mut sink);
        let model = extract_state_class_model(&file);
        let setter_ctx = SetterContext::from_model(&model, Some(&file), None);
        let hooks = emit_state_hooks_tsx(&model, &setter_ctx);
        assert!(
            hooks.contains(
                &"  const product = useEntity('product', (selectedId.length > 0 ? selectedId : 'item_1'));"
                    .to_string()
            ),
            "{hooks:?}"
        );
        // A field key is read directly.
        assert!(
            hooks.contains(
                &"  const [owner, updateOwner] = useEntity('owner', ownerId);".to_string()
            ),
            "{hooks:?}"
        );
    }
}

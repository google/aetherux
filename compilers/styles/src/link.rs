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

//! Writes resolved styles into a screen: `UINode.style`, `UINode.style_switch` and
//! `StyledRun.style`.

use std::collections::{BTreeSet, HashMap};

use expr_rust_proto::constant::ConstantKindOneof;
use expr_rust_proto::expr::ExprKindOneof;
use expr_rust_proto::ExprView;
use layout_rust_proto::{
    CommandView, NodeType, StyleCase, StyleOverride, StyleSwitch, StyleTable, UINodeMut,
    UINodeView, UIScreen,
};
use protobuf::{AsView as _, Parse as _, Serialize as _};

use crate::cascade::{cell_drops, child_path, resolve, LinkOptions};
use crate::inputs::{is_style_input_class, StyleInputs};
use crate::intent::{SemanticFlags, StyleIntent};
use crate::media::MediaInputs;
use crate::rules::RuleIndex;
use crate::table::TableBuilder;
use crate::table_layout::{
    collapse_map, fold_cell, is_cell, is_collapsing_table, CollapseMap, DroppedEdges,
};

/// Most cases one `StyleSwitch` may hold before the linker gives up on enumerating it.
pub const MAX_SWITCH_CASES: usize = 32;

/// The diagnostic code of a `className` expression the linker cannot bound by the stylesheet's
/// classes (`DiagnosticCode::DynamicClassNotBounded`).
pub const DYNAMIC_CLASS_NOT_BOUNDED: &str = "AE5006";

/// The diagnostic code of a node whose style cases would exceed [`MAX_SWITCH_CASES`]
/// (`DiagnosticCode::StyleSwitchTooWide`).
pub const STYLE_SWITCH_TOO_WIDE: &str = "AE5007";

/// A finding from linking one screen. Every finding is a warning, which the strict compiler
/// profile does not allow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkFinding {
    /// The diagnostic code: [`DYNAMIC_CLASS_NOT_BOUNDED`] or [`STYLE_SWITCH_TOO_WIDE`].
    pub code: &'static str,
    pub node_id: String,
    pub message: String,
}

/// Normalizes a class list: split on whitespace, dedup, sort, join with one space.
pub fn normalize_class_list(list: &str) -> String {
    list.split_whitespace().collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(" ")
}

/// The `StyleCase.key` for a class list and semantic flags: the normalized class list (leading
/// dots dropped), `|`, then the active flags in the order `disabled checked selected invalid`.
/// The core computes the same key from a node's live classes and flags
/// (`token_resolver::style_switch_key`); the equivalence test checks the two agree.
pub fn style_switch_key<'a>(
    classes: impl IntoIterator<Item = &'a str>,
    flags: SemanticFlags,
) -> String {
    let names: BTreeSet<&str> = classes
        .into_iter()
        .flat_map(str::split_whitespace)
        .map(|c| c.strip_prefix('.').unwrap_or(c))
        .filter(|c| !c.is_empty())
        .collect();
    let mut key = names.into_iter().collect::<Vec<_>>().join(" ");
    key.push('|');
    let active: Vec<&str> = [
        (flags.disabled, "disabled"),
        (flags.checked, "checked"),
        (flags.selected, "selected"),
        (flags.invalid, "invalid"),
    ]
    .iter()
    .filter(|(on, _)| *on)
    .map(|(_, n)| *n)
    .collect();
    key.push_str(&active.join(" "));
    key
}

/// Every string `expr` can evaluate to, when it is built only from string constants, `+`
/// (concatenation) and `?:` (whose condition may be anything). `None` when some leaf is not a
/// constant, or there are more than [`MAX_SWITCH_CASES`] results.
pub fn enumerate_strings(expr: ExprView<'_>) -> Option<BTreeSet<String>> {
    match expr.expr_kind() {
        ExprKindOneof::ConstExpr(c) => match c.constant_kind() {
            ConstantKindOneof::StringValue(s) => Some(BTreeSet::from([s.to_string()])),
            ConstantKindOneof::NullValue(_) => Some(BTreeSet::from([String::new()])),
            ConstantKindOneof::BoolValue(false) => Some(BTreeSet::from([String::new()])),
            _ => None,
        },
        ExprKindOneof::CallExpr(call) => {
            let function = call.function().to_str().ok()?;
            let args: Vec<ExprView<'_>> = call.args().iter().collect();
            match (function, args.as_slice()) {
                ("_?_:_", [_, then, otherwise]) => {
                    let mut out = enumerate_strings(*then)?;
                    out.extend(enumerate_strings(*otherwise)?);
                    (out.len() <= MAX_SWITCH_CASES).then_some(out)
                }
                ("_+_", [left, right]) => {
                    let l = enumerate_strings(*left)?;
                    let r = enumerate_strings(*right)?;
                    if l.len() * r.len() > MAX_SWITCH_CASES {
                        return None;
                    }
                    Some(l.iter().flat_map(|a| r.iter().map(move |b| format!("{a}{b}"))).collect())
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Most shapes [`class_expr_lists`] follows before giving up.
const MAX_SHAPES: usize = 64;

/// A piece of a class expression's value: known text, or a part the linker cannot know.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Piece {
    Text(String),
    Unknown,
}

fn concat_shape(mut a: Vec<Piece>, b: &[Piece]) -> Vec<Piece> {
    for piece in b {
        match (a.last_mut(), piece) {
            (Some(Piece::Text(l)), Piece::Text(r)) => l.push_str(r),
            (Some(Piece::Unknown), Piece::Unknown) => {}
            _ => a.push(piece.clone()),
        }
    }
    a
}

/// Every shape `expr`'s value can take. String and integer constants are text; `+`
/// concatenates; `?:` and `||` take either side; `a && b` is `b` or empty (a falsy class
/// value renders no class). Anything else is [`Piece::Unknown`]. `None` past [`MAX_SHAPES`].
fn class_expr_shapes(expr: ExprView<'_>) -> Option<BTreeSet<Vec<Piece>>> {
    let text = |s: String| {
        Some(BTreeSet::from([if s.is_empty() { Vec::new() } else { vec![Piece::Text(s)] }]))
    };
    match expr.expr_kind() {
        ExprKindOneof::ConstExpr(c) => match c.constant_kind() {
            ConstantKindOneof::StringValue(s) => text(s.to_string()),
            ConstantKindOneof::Int64Value(n) => text(n.to_string()),
            ConstantKindOneof::Uint64Value(n) => text(n.to_string()),
            ConstantKindOneof::NullValue(_) | ConstantKindOneof::BoolValue(false) => {
                text(String::new())
            }
            _ => Some(BTreeSet::from([vec![Piece::Unknown]])),
        },
        ExprKindOneof::CallExpr(call) => {
            let function = call.function().to_str().unwrap_or_default();
            let args: Vec<ExprView<'_>> = call.args().iter().collect();
            let out: BTreeSet<Vec<Piece>> = match (function, args.as_slice()) {
                ("_?_:_", [_, a, b]) | ("_||_", [a, b]) => {
                    let mut out = class_expr_shapes(*a)?;
                    out.extend(class_expr_shapes(*b)?);
                    out
                }
                ("_&&_", [_, b]) => {
                    let mut out = class_expr_shapes(*b)?;
                    out.insert(Vec::new());
                    out
                }
                ("_+_", [a, b]) => {
                    let (l, r) = (class_expr_shapes(*a)?, class_expr_shapes(*b)?);
                    if l.len() * r.len() > MAX_SHAPES {
                        return None;
                    }
                    l.iter()
                        .flat_map(|x| r.iter().map(move |y| concat_shape(x.clone(), y)))
                        .collect()
                }
                _ => BTreeSet::from([vec![Piece::Unknown]]),
            };
            (out.len() <= MAX_SHAPES).then_some(out)
        }
        _ => Some(BTreeSet::from([vec![Piece::Unknown]])),
    }
}

/// The whitespace-separated class tokens of a shape. An unknown part is taken not to hold
/// whitespace, so it stays inside the token around it.
fn shape_tokens(shape: &[Piece]) -> Vec<Vec<Piece>> {
    let mut tokens: Vec<Vec<Piece>> = Vec::new();
    let mut current: Vec<Piece> = Vec::new();
    for piece in shape {
        match piece {
            Piece::Unknown => current.push(Piece::Unknown),
            Piece::Text(t) => {
                for ch in t.chars() {
                    if ch.is_whitespace() {
                        if !current.is_empty() {
                            tokens.push(std::mem::take(&mut current));
                        }
                    } else if let Some(Piece::Text(last)) = current.last_mut() {
                        last.push(ch);
                    } else {
                        current.push(Piece::Text(ch.to_string()));
                    }
                }
            }
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// Whether class `name` fits `token`, an unknown part matching any run of characters.
fn token_matches(token: &[Piece], name: &str) -> bool {
    match token.split_first() {
        None => name.is_empty(),
        Some((Piece::Text(t), rest)) => {
            name.strip_prefix(t.as_str()).is_some_and(|n| token_matches(rest, n))
        }
        Some((Piece::Unknown, rest)) => name
            .char_indices()
            .map(|(i, _)| i)
            .chain([name.len()])
            .any(|i| token_matches(rest, &name[i..])),
    }
}

/// Every class list a `className` expression can produce that the stylesheet can tell
/// apart. String constants, `+`, `?:`, `&&` and `||` are followed exactly. A token with an
/// unknown part and some known text (`"btn-" + variant`) is bounded by `vocabulary`, the
/// classes the stylesheet has rules for: it is one of the classes that fit it (`btn-primary`,
/// `btn-ghost`) or a class no rule names, which styles like no class at all. Clients drop
/// classes no case lists before looking a case up, so those values find their case. `Err`
/// (a finding message) when a token is entirely unknown (`className={props.className}`) or
/// there are more than [`MAX_SWITCH_CASES`] lists.
pub fn class_expr_lists(
    expr: ExprView<'_>,
    vocabulary: impl Fn() -> BTreeSet<String>,
) -> Result<BTreeSet<String>, String> {
    let too_many = || {
        format!(
            "className can produce more than {MAX_SWITCH_CASES} class lists the stylesheet \
             tells apart; its dynamic classes are not applied on Android and iOS"
        )
    };
    let shapes = class_expr_shapes(expr).ok_or_else(too_many)?;
    let mut vocab: Option<BTreeSet<String>> = None;
    let mut lists: BTreeSet<String> = BTreeSet::new();
    for shape in &shapes {
        let mut partial: BTreeSet<Vec<String>> = BTreeSet::from([Vec::new()]);
        for token in shape_tokens(shape) {
            let options: Vec<Option<String>> = if !token.contains(&Piece::Unknown) {
                let Some(Piece::Text(t)) = token.first() else { continue };
                vec![Some(t.clone())]
            } else if token.iter().all(|p| *p == Piece::Unknown) {
                return Err(format!(
                    "className includes a value the style linker cannot bound (only string \
                     constants, `+`, `?:`, `&&`, `||` and a known prefix or suffix such as \
                     `\"btn-\" + variant` are supported); its dynamic classes are not applied \
                     on Android and iOS"
                ));
            } else {
                let vocab = vocab.get_or_insert_with(&vocabulary);
                std::iter::once(None)
                    .chain(vocab.iter().filter(|c| token_matches(&token, c)).cloned().map(Some))
                    .collect()
            };
            partial = partial
                .into_iter()
                .flat_map(|p| {
                    options.iter().map(move |o| {
                        let mut p = p.clone();
                        p.extend(o.clone());
                        p
                    })
                })
                .collect();
            if partial.len() > MAX_SWITCH_CASES {
                return Err(too_many());
            }
        }
        lists.extend(partial.into_iter().map(|p| p.join(" ")));
        if lists.len() > MAX_SWITCH_CASES {
            return Err(too_many());
        }
    }
    Ok(lists)
}

/// Drops the classes no case of a `StyleSwitch` lists from a live class list, so a class the
/// linker had no reason to enumerate (one no rule names) does not hide the case of the rest.
/// `case_keys` are the switch's `StyleCase.key`s. Clients do the same before computing the
/// key (`core::token_resolver`, `style_switch.ts`).
pub fn known_switch_classes<'a>(
    classes: impl IntoIterator<Item = &'a str>,
    case_keys: &[&str],
) -> Vec<&'a str> {
    let known: BTreeSet<&str> = case_keys
        .iter()
        .flat_map(|k| k.split('|').next().unwrap_or_default().split_whitespace())
        .collect();
    classes
        .into_iter()
        .flat_map(str::split_whitespace)
        .filter(|c| known.contains(c.strip_prefix('.').unwrap_or(c)))
        .collect()
}

/// The classes each node can gain or lose through a `TOGGLE_CLASS` command anywhere in the
/// screen, by target node id.
pub fn collect_class_toggles(root: UINodeView<'_>) -> HashMap<String, BTreeSet<String>> {
    fn command(cmd: CommandView<'_>, out: &mut HashMap<String, BTreeSet<String>>) {
        if cmd.has_toggle_class_params() {
            let p = cmd.toggle_class_params();
            let class = p.class_name().to_str().unwrap_or_default();
            let class = class.strip_prefix('.').unwrap_or(class);
            if !class.is_empty() {
                out.entry(p.target_node_id().to_string()).or_default().insert(class.to_string());
            }
        }
        if cmd.has_delayed_command_params() {
            command(cmd.delayed_command_params().command(), out);
        }
        for c in cmd.parallel_command_params().commands() {
            command(c, out);
        }
        for c in cmd.batch_params().commands() {
            command(c, out);
        }
        let conditional = cmd.conditional_params();
        for c in conditional.then_commands().iter().chain(conditional.else_commands().iter()) {
            command(c, out);
        }
        let server = cmd.server_action_params();
        for c in server.on_success().iter().chain(server.on_error().iter()) {
            command(c, out);
        }
        let camera = cmd.camera_params();
        for c in camera.on_success().iter().chain(camera.on_error().iter()) {
            command(c, out);
        }
    }
    fn node(n: UINodeView<'_>, out: &mut HashMap<String, BTreeSet<String>>) {
        for action in n.actions() {
            for c in action.commands() {
                command(c, out);
            }
        }
        for child in n.children() {
            node(child, out);
        }
    }
    let mut out = HashMap::new();
    node(root, &mut out);
    out
}

/// The semantic flags of `node` that a state binding can change at runtime.
pub fn bound_flags(node: UINodeView<'_>) -> SemanticFlags {
    use layout_rust_proto::BindingField;
    let mut f = SemanticFlags::default();
    for b in node.state_bindings() {
        if let Some(field) = aether_style_kv::effective_binding_field(b) {
            match field {
                BindingField::Disabled | BindingField::A11YDisabled => f.disabled = true,
                BindingField::Checked | BindingField::A11YChecked => f.checked = true,
                BindingField::IsSelected | BindingField::A11YSelected => f.selected = true,
                BindingField::A11YInvalid => f.invalid = true,
                _ => {}
            }
        }
    }
    f
}

/// The prefix of a state binding key that adds class `NAME` while its value is truthy.
pub const CLASS_BINDING_PREFIX: &str = "class=";

/// The classes `node`'s `class=NAME` state bindings add or remove at runtime. The linker's own
/// input classes are not included: style inputs (`__ae_v<n>`, [`crate::inputs`]) stand for
/// enumerated override values, which web renders inline, and media inputs (`__ae_m<n>`,
/// [`crate::media`]) for media queries, which web renders as `@media` rules.
pub fn bound_classes(node: UINodeView<'_>) -> BTreeSet<String> {
    node.state_bindings()
        .iter()
        .filter_map(|b| {
            let name = b.key().to_str().unwrap_or_default().strip_prefix(CLASS_BINDING_PREFIX)?;
            let name = name.strip_prefix('.').unwrap_or(name);
            (!name.is_empty() && !is_style_input_class(name)).then(|| name.to_string())
        })
        .collect()
}

/// Every flag combination: bound flags take both values, the rest keep `base`.
fn flag_combos(base: SemanticFlags, bound: SemanticFlags) -> Vec<SemanticFlags> {
    let mut out = vec![base];
    let axes: [(bool, fn(&mut SemanticFlags, bool)); 4] = [
        (bound.disabled, |f, v| f.disabled = v),
        (bound.checked, |f, v| f.checked = v),
        (bound.selected, |f, v| f.selected = v),
        (bound.invalid, |f, v| f.invalid = v),
    ];
    for (is_bound, set) in axes {
        if !is_bound {
            continue;
        }
        out = out
            .into_iter()
            .flat_map(|f| {
                let (mut on, mut off) = (f, f);
                set(&mut on, true);
                set(&mut off, false);
                [off, on]
            })
            .collect();
    }
    out
}

/// Resolves `node` and its subtree into `table`, writing each node's `style`, a `style_switch`
/// for a node whose class list, semantic flags, enumerable style overrides ([`crate::inputs`])
/// or matching `@media` rules ([`crate::media`]) change at runtime, and each styled run's
/// `style`. Returns the findings. [`ScreenBytes::link`] also registers the media queries.
pub fn link_tree(
    node: UINodeMut<'_>,
    index: &RuleIndex,
    opts: &LinkOptions,
    table: &mut TableBuilder,
) -> Vec<LinkFinding> {
    let mut node = node;
    if opts.table_layout {
        crate::table_layout::lay_out_native_tables(&mut node);
    }
    let toggles = collect_class_toggles(node.as_view());
    let mut findings = Vec::new();
    walk(node, index, opts, &toggles, table, &mut findings, None);
    findings
}

/// Stamps each of `node`'s state bindings with the renderer passes a change to it can invalidate
/// ([`aether_style_kv::binding_phases`]), so the core reports a re-evaluated node's dirty phases
/// without diffing it. A binding the table does not know, or that costs every phase anyway, is
/// left unstamped: absent means every phase, and saves the field's two bytes.
fn stamp_binding_phases(node: &mut UINodeMut<'_>) {
    let node_type = node.r#type();
    let mut bindings = node.state_bindings_mut();
    for i in 0..bindings.len() {
        let Some(mut binding) = bindings.get_mut(i) else {
            continue;
        };
        match aether_style_kv::binding_phases_for_binding(node_type, binding.as_view()) {
            Some(phases) if phases != aether_style_kv::BINDING_PHASES_ALL => {
                binding.set_phases(u32::from(phases))
            }
            _ => binding.clear_phases(),
        }
    }
}

fn walk(
    mut node: UINodeMut<'_>,
    index: &RuleIndex,
    opts: &LinkOptions,
    toggles: &HashMap<String, BTreeSet<String>>,
    table: &mut TableBuilder,
    findings: &mut Vec<LinkFinding>,
    collapse: Option<(&CollapseMap, &[usize])>,
) {
    crate::inputs::reset(&mut node);
    if opts.builtin_classes {
        crate::builtin::add_size_class_bindings(&mut node);
    }
    let mut intent = StyleIntent::from_ui_node(node.as_view());
    if opts.builtin_classes {
        intent = intent.with_builtin_classes(node.as_view());
    }
    let drops = cell_drops(collapse);
    let mut resolved = resolve(&intent, index, opts);
    fold_cell(&intent, drops, opts, &mut resolved);
    node.set_style(table.intern(&resolved));
    let mut inputs = StyleInputs::collect(node.as_view());
    let mut media = MediaInputs::default();
    let switch = build_switch(
        &node.as_view(),
        &intent,
        drops,
        index,
        opts,
        toggles,
        &mut inputs,
        &mut media,
        table,
        findings,
    );
    // `@media` rules whose query holds everywhere on mobile apply unconditionally.
    if !media.always().is_empty() {
        let mut always = intent.clone();
        always.active_media = media.always().iter().cloned().collect();
        let mut resolved = resolve(&always, index, opts);
        fold_cell(&always, drops, opts, &mut resolved);
        node.set_style(table.intern(&resolved));
    }
    if let Some(switch) = switch {
        node.set_style_switch(switch);
        inputs.write(&mut node);
        media.write(&mut node);
    }
    stamp_binding_phases(&mut node);
    let own = (opts.table_layout && is_collapsing_table(&intent, &resolved))
        .then(|| collapse_map(node.as_view(), index, opts));
    let is_cell = is_cell(intent.semantic_tag);

    // Every styled run's classes: the node's own runs, its truncation indicator's, and each rich
    // text component's style (which the core copies into `styled_runs` on device, `style` and all,
    // when it lays out a translated rich text).
    for i in 0..node.styled_runs().len() {
        if let Some(mut run) = node.styled_runs_mut().get_mut(i) {
            resolve_run_classes(&mut run, &intent.node_id, index, opts, table);
        }
    }
    if node.has_truncation_indicator() {
        let mut indicator = node.truncation_indicator_mut();
        for i in 0..indicator.styled_runs().len() {
            if let Some(mut run) = indicator.styled_runs_mut().get_mut(i) {
                resolve_run_classes(&mut run, &intent.node_id, index, opts, table);
            }
        }
    }
    for i in 0..node.rich_text_components().len() {
        if let Some(mut component) = node.rich_text_components_mut().get_mut(i) {
            if component.has_style() {
                resolve_run_classes(
                    &mut component.style_mut(),
                    &intent.node_id,
                    index,
                    opts,
                    table,
                );
            }
        }
    }

    for i in 0..node.children().len() {
        let path = child_path(own.as_ref(), collapse, is_cell, i);
        let ctx = path.as_ref().map(|(m, p)| (*m, p.as_slice()));
        if let Some(child) = node.children_mut().get_mut(i) {
            walk(child, index, opts, toggles, table, findings, ctx);
        }
    }
}

/// Resolves a styled run's `class_selectors` into its interned `style`, which the core's packed
/// span builder applies for the native renderers (the selectors are then stripped from their
/// wire, [`strip_for_native`]). A run without classes keeps its style.
fn resolve_run_classes(
    run: &mut layout_rust_proto::StyledRunMut<'_>,
    node_id: &str,
    index: &RuleIndex,
    opts: &LinkOptions,
    table: &mut TableBuilder,
) {
    if run.class_selectors().is_empty() {
        return;
    }
    let run_intent = StyleIntent {
        node_id: node_id.to_string(),
        node_type: NodeType::Text,
        semantic_tag: run.semantic_tag(),
        progress_style: layout_rust_proto::ProgressStyle::Linear,
        static_classes: run
            .class_selectors()
            .iter()
            .map(|c| {
                let c = c.to_str().unwrap_or_default();
                c.strip_prefix('.').unwrap_or(c).to_string()
            })
            .collect(),
        has_dynamic_classes: false,
        flags: SemanticFlags::default(),
        inline: None,
        inline_hover: None,
        inline_pressed: None,
        animation: None,
        active_media: Default::default(),
    };
    run.set_style(table.intern(&resolve(&run_intent, index, opts)));
}

/// The prefix dev builds put on serialized screens (`core` strips it).
const DEV_MARKER: [u8; 4] = [0xAE, 0x0B, 0x1D, 0x1D];

/// A serialized `UIScreen` being linked. Any dev marker is kept and written back.
pub struct ScreenBytes {
    dev_marker: bool,
    pub screen: UIScreen,
}

impl ScreenBytes {
    /// `None` when `bytes` is not a screen with a root node.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let (dev_marker, body) = match bytes.strip_prefix(&DEV_MARKER) {
            Some(rest) => (true, rest),
            None => (false, bytes),
        };
        if body.is_empty() {
            return None;
        }
        let screen = UIScreen::parse(body).ok()?;
        if !screen.has_root() {
            return None;
        }
        Some(Self { dev_marker, screen })
    }

    /// Links the screen's tree into `table` with CSS semantics. A route table from an earlier link
    /// is dropped: the new ids index `table`.
    pub fn link(&mut self, index: &RuleIndex, table: &mut TableBuilder) -> Vec<LinkFinding> {
        self.screen.clear_route_styles();
        if !self.screen.has_root() {
            return Vec::new();
        }
        let findings = link_tree(self.screen.root_mut(), index, &LinkOptions::CSS, table);
        crate::media::register_media_queries(&mut self.screen, index);
        findings
    }

    /// Stamps the hash of the finished table the ids index and serializes the screen.
    pub fn finish(mut self, styles_hash: &str) -> Vec<u8> {
        self.screen.set_style_table_hash(styles_hash);
        self.serialize()
    }

    /// [`Self::finish`] for a screen whose ids index the app table `app_hash` plus `route`, its
    /// route table (`None` when the app table holds every style the screen uses).
    pub fn finish_route(mut self, app_hash: &str, route: Option<StyleTable>) -> Vec<u8> {
        match route {
            Some(route) => self.screen.set_route_styles(route),
            None => self.screen.clear_route_styles(),
        }
        self.finish(app_hash)
    }

    fn serialize(&self) -> Vec<u8> {
        let body = self.screen.serialize().map(|b| b.to_vec()).unwrap_or_default();
        if self.dev_marker {
            [DEV_MARKER.as_slice(), &body].concat()
        } else {
            body
        }
    }
}

/// Rewrites every style id the linker writes into `screen` through `f`: `UINode.style`,
/// `StyleCase.style` and `StyledRun.style`, on the root and its `children`. Id 0 (no style) is
/// never passed to `f`.
pub fn remap_style_ids(screen: &mut UIScreen, f: &mut dyn FnMut(u32) -> u32) {
    fn node(mut n: UINodeMut<'_>, f: &mut dyn FnMut(u32) -> u32) {
        let id = n.style();
        if id != 0 {
            n.set_style(f(id));
        }
        if n.has_style_switch() {
            for i in 0..n.style_switch().cases().len() {
                let mut sw = n.style_switch_mut();
                let mut cases = sw.cases_mut();
                if let Some(mut case) = cases.get_mut(i) {
                    let id = case.style();
                    if id != 0 {
                        case.set_style(f(id));
                    }
                }
            }
        }
        for i in 0..n.styled_runs().len() {
            let mut runs = n.styled_runs_mut();
            if let Some(mut run) = runs.get_mut(i) {
                let id = run.style();
                if id != 0 {
                    run.set_style(f(id));
                }
            }
        }
        for i in 0..n.children().len() {
            if let Some(child) = n.children_mut().get_mut(i) {
                node(child, f);
            }
        }
    }
    if screen.has_root() {
        node(screen.root_mut(), f);
    }
}

/// Every nonzero style id [`remap_style_ids`] would visit in `screen`.
pub fn style_ids(screen: &UIScreen) -> BTreeSet<u32> {
    fn node(n: UINodeView<'_>, out: &mut BTreeSet<u32>) {
        out.insert(n.style());
        if n.has_style_switch() {
            out.extend(n.style_switch().cases().iter().map(|c| c.style()));
        }
        out.extend(n.styled_runs().iter().map(|r| r.style()));
        for child in n.children() {
            node(child, out);
        }
    }
    let mut out = BTreeSet::new();
    if screen.has_root() {
        node(screen.root(), &mut out);
    }
    out.remove(&0);
    out
}

/// Drops from a linked screen the style fields native clients never read (design doc §7.1),
/// since its `StyleTable` sets carry them: on every node the linker reached (the root and its
/// `children`), `layout_style`, `hover_style`, `active_style`, the `class_selectors` unless a
/// `style_switch` selects on them, the `style_overrides` whose values the switch enumerates
/// (`StyleOverride.enumerated`), and the `class_selectors` of its styled runs (its own, its
/// truncation indicator's and its rich text components'); and the screen's
/// web-only `css_passthrough`. A `<picture>` image's `image_sources` become the bindings that
/// choose among them ([`crate::picture::lower_image_sources`]). Web SSR keeps rendering from the
/// unstripped screen. A screen without a `style_table_hash` is not linked and is left alone.
pub fn strip_for_native(screen: &mut UIScreen) {
    if screen.style_table_hash().to_str().unwrap_or_default().is_empty() {
        return;
    }
    screen.set_css_passthrough("");
    if screen.has_root() {
        strip_node(screen.root_mut());
    }
}

fn strip_node(mut node: UINodeMut<'_>) {
    crate::picture::lower_image_sources(&mut node);
    node.clear_layout_style();
    node.clear_hover_style();
    node.clear_active_style();
    if !node.has_style_switch() {
        node.class_selectors_mut().clear();
    }
    if node.style_overrides().iter().any(|o| o.enumerated()) {
        let kept: Vec<StyleOverride> = node
            .style_overrides()
            .iter()
            .filter(|o| !o.enumerated())
            .map(|o| o.to_owned())
            .collect();
        node.style_overrides_mut().clear();
        for o in kept {
            node.style_overrides_mut().push(o);
        }
    }
    for i in 0..node.styled_runs().len() {
        if let Some(mut run) = node.styled_runs_mut().get_mut(i) {
            run.class_selectors_mut().clear();
        }
    }
    if node.has_truncation_indicator() {
        let mut indicator = node.truncation_indicator_mut();
        for i in 0..indicator.styled_runs().len() {
            if let Some(mut run) = indicator.styled_runs_mut().get_mut(i) {
                run.class_selectors_mut().clear();
            }
        }
    }
    for i in 0..node.rich_text_components().len() {
        if let Some(mut component) = node.rich_text_components_mut().get_mut(i) {
            if component.has_style() {
                component.style_mut().class_selectors_mut().clear();
            }
        }
    }
    for i in 0..node.children().len() {
        if let Some(child) = node.children_mut().get_mut(i) {
            strip_node(child);
        }
    }
}

/// The bytes a native client receives for a linked `screen`: [`strip_for_native`] applied.
pub fn native_screen_bytes(screen: &UIScreen) -> Vec<u8> {
    let mut screen = screen.clone();
    strip_for_native(&mut screen);
    screen.serialize().map(|b| b.to_vec()).unwrap_or_default()
}

/// [`native_screen_bytes`] over serialized screen bytes, keeping any dev marker. Bytes that are
/// not a linked screen are returned unchanged.
pub fn native_wire_bytes(bytes: &[u8]) -> Vec<u8> {
    let Some(mut screen) = ScreenBytes::parse(bytes) else {
        return bytes.to_vec();
    };
    if screen.screen.style_table_hash().to_str().unwrap_or_default().is_empty() {
        return bytes.to_vec();
    }
    strip_for_native(&mut screen.screen);
    screen.serialize()
}

/// The cases of a node whose class list or semantic flags change at runtime: every reachable
/// (class list, flags) pair as its `StyleCase.key` and the intent it resolves. `Ok(None)` when
/// the node's classes and flags are fixed; `Err` (a finding message) when they cannot be
/// enumerated within [`MAX_SWITCH_CASES`]. A `class_expr` is enumerated by [`class_expr_lists`]
/// against `index`'s class names; one that cannot be bounded is reported in `findings` and only
/// its static classes take part. Web SSR and [`link_tree`] share this, so
/// both platforms see the same cases.
pub fn switch_cases(
    node: UINodeView<'_>,
    intent: &StyleIntent,
    index: &RuleIndex,
    toggles: &HashMap<String, BTreeSet<String>>,
    findings: &mut Vec<LinkFinding>,
) -> Option<Vec<(String, StyleIntent)>> {
    let mut toggled: BTreeSet<String> = toggles.get(&intent.node_id).cloned().unwrap_or_default();
    toggled.extend(bound_classes(node));
    let bound = bound_flags(node);
    let has_bound_flags = bound != SemanticFlags::default();
    if !node.has_class_expr() && toggled.is_empty() && !has_bound_flags {
        return None;
    }
    let statics = intent.static_classes.join(" ");
    let mut lists: BTreeSet<String> = BTreeSet::from([normalize_class_list(&statics)]);
    if node.has_class_expr() {
        match class_expr_lists(node.class_expr(), || index.class_names()) {
            Ok(values) => {
                lists = values
                    .iter()
                    .map(|v| normalize_class_list(&format!("{statics} {v}")))
                    .collect();
            }
            Err(message) => findings.push(LinkFinding {
                code: DYNAMIC_CLASS_NOT_BOUNDED,
                node_id: intent.node_id.clone(),
                message,
            }),
        }
    }
    // The size classes a bound `size` toggles are exclusive (one size holds at a time): each
    // group of them adds one case per size and one with none, not every subset.
    let mut size_groups: std::collections::BTreeMap<&str, Vec<String>> = Default::default();
    toggled.retain(|class| match crate::builtin::exclusive_size_group(class) {
        Some(prefix) => {
            size_groups.entry(prefix).or_default().push(class.clone());
            false
        }
        None => true,
    });
    for members in size_groups.values() {
        lists = lists
            .into_iter()
            .flat_map(|l| {
                let base: BTreeSet<&str> =
                    l.split_whitespace().filter(|c| !members.iter().any(|m| m == c)).collect();
                let mut out = vec![base.iter().copied().collect::<Vec<_>>().join(" ")];
                for member in members {
                    let mut with = base.clone();
                    with.insert(member.as_str());
                    out.push(with.into_iter().collect::<Vec<_>>().join(" "));
                }
                out
            })
            .collect();
    }
    // A TOGGLE_CLASS or a `class=NAME` binding can add or remove each toggled class
    // whatever the list was.
    for class in &toggled {
        lists = lists
            .into_iter()
            .flat_map(|l| {
                let mut without: BTreeSet<&str> = l.split_whitespace().collect();
                without.remove(class.as_str());
                let mut with = without.clone();
                with.insert(class.as_str());
                [
                    without.into_iter().collect::<Vec<_>>().join(" "),
                    with.into_iter().collect::<Vec<_>>().join(" "),
                ]
            })
            .collect();
    }
    let flag_sets = flag_combos(intent.flags, bound);
    if lists.len() * flag_sets.len() > MAX_SWITCH_CASES {
        findings.push(LinkFinding {
            code: STYLE_SWITCH_TOO_WIDE,
            node_id: intent.node_id.clone(),
            message: format!(
                "{} class lists x {} semantic flag combinations exceed the {MAX_SWITCH_CASES} \
                 style cases a node may have; its state-dependent styles are not applied on \
                 Android and iOS",
                lists.len(),
                flag_sets.len()
            ),
        });
        return None;
    }
    let mut out = Vec::with_capacity(lists.len() * flag_sets.len());
    for list in &lists {
        for flags in &flag_sets {
            let mut case_intent = intent.clone();
            case_intent.has_dynamic_classes = false;
            case_intent.static_classes = list.split_whitespace().map(str::to_string).collect();
            case_intent.flags = *flags;
            out.push((style_switch_key([list.as_str()], *flags), case_intent));
        }
    }
    Some(out)
}

/// The node's `StyleSwitch`, or `None` when its classes, flags, enumerable overrides and
/// matching `@media` rules are fixed (or cannot be enumerated, which is reported). Each
/// class/flag case is multiplied by the reachable answers of its media queries (`media`,
/// [`crate::media`]) and then by the reachable combinations of `inputs` ([`crate::inputs`]):
/// the case key adds the input classes that are on, the case resolves the `@media` rules whose
/// queries hold, and its style has the overrides' values laid over every combo. Media queries
/// that would take the switch past [`MAX_SWITCH_CASES`] are not enumerated, and overrides that
/// would are demoted to runtime overrides (both reported); `inputs` and `media` keep only what
/// the switch enumerates (`media` keeps its always-true queries).
#[allow(clippy::too_many_arguments)]
fn build_switch(
    node: &UINodeView<'_>,
    intent: &StyleIntent,
    drops: DroppedEdges,
    index: &RuleIndex,
    opts: &LinkOptions,
    toggles: &HashMap<String, BTreeSet<String>>,
    inputs: &mut StyleInputs,
    media: &mut MediaInputs,
    table: &mut TableBuilder,
    findings: &mut Vec<LinkFinding>,
) -> Option<StyleSwitch> {
    let reported = findings.len();
    let (cases, only_inputs) = match switch_cases(*node, intent, index, toggles, findings) {
        Some(cases) => (cases, false),
        None if findings.len() > reported => {
            *inputs = StyleInputs::default();
            return None;
        }
        None => {
            let statics = normalize_class_list(&intent.static_classes.join(" "));
            let mut case_intent = intent.clone();
            case_intent.static_classes = statics.split_whitespace().map(str::to_string).collect();
            (vec![(style_switch_key([statics.as_str()], intent.flags), case_intent)], true)
        }
    };
    *media = MediaInputs::collect(cases.iter().map(|(_, i)| i), index, opts);
    if cases.len() * media.combinations() > MAX_SWITCH_CASES {
        findings.push(LinkFinding {
            code: STYLE_SWITCH_TOO_WIDE,
            node_id: intent.node_id.clone(),
            message: format!(
                "{} style cases x {} media query combinations ({}) exceed the \
                 {MAX_SWITCH_CASES} style cases a node may have; its `@media` rules are not \
                 applied on Android and iOS",
                cases.len(),
                media.combinations(),
                media.queries().join(", ")
            ),
        });
        media.drop_inputs();
    }
    if only_inputs && inputs.is_empty() && media.is_empty() {
        *inputs = StyleInputs::default();
        return None;
    }
    let demoted = inputs.fit(cases.len() * media.combinations(), MAX_SWITCH_CASES);
    if !demoted.is_empty() {
        let fields: Vec<String> = demoted
            .iter()
            .map(|f| aether_style_kv::style_field_spec(*f).map_or("?", |s| s.css).to_string())
            .collect();
        findings.push(LinkFinding {
            code: STYLE_SWITCH_TOO_WIDE,
            node_id: intent.node_id.clone(),
            message: format!(
                "the conditions of its bound style values would need more than \
                 {MAX_SWITCH_CASES} style cases, so {} stay runtime overrides (evaluated and \
                 parsed on every change); move independent conditions onto child nodes",
                fields.join(", ")
            ),
        });
    }
    if only_inputs && inputs.is_empty() && media.is_empty() {
        return None;
    }
    let assignments = if inputs.is_empty() { vec![Vec::new()] } else { inputs.assignments() };
    let mut switch = StyleSwitch::new();
    for (key, case_intent) in cases {
        for media_on in media.assignments() {
            let mut case_intent = case_intent.clone();
            case_intent.active_media = media.active(&media_on);
            let mut resolved = resolve(&case_intent, index, opts);
            fold_cell(&case_intent, drops, opts, &mut resolved);
            for on in &assignments {
                let (key, style) = if inputs.is_empty() && media.is_empty() {
                    (key.clone(), table.intern(&resolved))
                } else {
                    let mut with_values = resolved.clone();
                    inputs.apply(on, &mut with_values);
                    let classes = case_intent
                        .static_classes
                        .iter()
                        .cloned()
                        .chain(inputs.classes(on))
                        .chain(media.classes(&media_on));
                    let key = style_switch_key(
                        classes.collect::<Vec<_>>().iter().map(String::as_str),
                        case_intent.flags,
                    );
                    (key, table.intern(&with_values))
                };
                let mut case = StyleCase::new();
                case.set_key(key);
                case.set_style(style);
                switch.cases_mut().push(case);
            }
        }
    }
    Some(switch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::materialize;
    use expr_rust_proto::expr::{Call, Ident};
    use expr_rust_proto::{Constant, Expr};

    fn s(v: &str) -> Expr {
        let mut c = Constant::new();
        c.set_string_value(v.to_string());
        let mut e = Expr::new();
        e.set_const_expr(c);
        e
    }

    fn ident(name: &str) -> Expr {
        let mut i = Ident::new();
        i.set_name(name.to_string());
        let mut e = Expr::new();
        e.set_ident_expr(i);
        e
    }

    fn call(function: &str, args: Vec<Expr>) -> Expr {
        let mut c = Call::new();
        c.set_function(function.to_string());
        for a in args {
            c.args_mut().push(a);
        }
        let mut e = Expr::new();
        e.set_call_expr(c);
        e
    }

    #[test]
    fn enumerates_concatenated_ternaries() {
        // "a theme-" + (cond ? "light" : "dark")
        let e = call(
            "_+_",
            vec![s("a theme-"), call("_?_:_", vec![ident("cond"), s("light"), s("dark")])],
        );
        let got = enumerate_strings(e.as_view()).unwrap();
        assert_eq!(
            got.into_iter().collect::<Vec<_>>(),
            vec!["a theme-dark".to_string(), "a theme-light".to_string()]
        );
    }

    #[test]
    fn rejects_non_constant_leaves() {
        let e = call("_+_", vec![s("btn-"), ident("variant")]);
        assert!(enumerate_strings(e.as_view()).is_none());
    }

    #[test]
    fn switch_keys_carry_flags_after_the_class_list() {
        let flags = SemanticFlags { disabled: true, invalid: true, ..Default::default() };
        assert_eq!(style_switch_key(["b .a", "a"], flags), "a b|disabled invalid");
        assert_eq!(style_switch_key([""], SemanticFlags::default()), "|");
    }

    #[test]
    fn bound_flags_enumerate_both_values() {
        let bound = SemanticFlags { checked: true, selected: true, ..Default::default() };
        let base = SemanticFlags { disabled: true, ..Default::default() };
        let combos = flag_combos(base, bound);
        assert_eq!(combos.len(), 4);
        assert!(combos.iter().all(|f| f.disabled && !f.invalid));
    }

    fn strip_fixture() -> UIScreen {
        let mut run = layout_rust_proto::StyledRun::new();
        run.class_selectors_mut().push("em");
        run.set_style(3);
        let mut child = layout_rust_proto::UINode::new();
        child.set_id("c");
        child.class_selectors_mut().push("card");
        child.layout_style_mut().set_opacity(0.5);
        child.hover_style_mut().layout_style_mut().set_opacity(1.0);
        child.active_style_mut().layout_style_mut().set_opacity(0.2);
        child.styled_runs_mut().push(run);
        child.set_style(1);
        let mut switched = layout_rust_proto::UINode::new();
        switched.set_id("s");
        switched.class_selectors_mut().push("tab");
        switched.style_switch_mut().cases_mut().push(StyleCase::new());
        switched.set_style(2);
        let mut root = layout_rust_proto::UINode::new();
        root.set_id("r");
        root.children_mut().push(child);
        root.children_mut().push(switched);
        let mut screen = UIScreen::new();
        screen.set_css_passthrough(".x{filter:blur(1px)}");
        screen.set_root(root);
        screen
    }

    #[test]
    fn native_screens_keep_only_what_the_table_does_not_resolve() {
        let mut screen = strip_fixture();
        screen.set_style_table_hash("h");
        strip_for_native(&mut screen);
        assert!(screen.css_passthrough().is_empty());
        let child = screen.root().children().get(0).unwrap();
        assert!(!child.has_layout_style() && !child.has_hover_style() && !child.has_active_style());
        assert!(child.class_selectors().is_empty());
        assert_eq!(child.style(), 1);
        let run = child.styled_runs().get(0).unwrap();
        assert!(run.class_selectors().is_empty());
        assert_eq!(run.style(), 3);
        // A switch selects its case on the live class list.
        let switched = screen.root().children().get(1).unwrap();
        assert_eq!(switched.class_selectors().len(), 1);
        assert!(switched.has_style_switch());
    }

    #[test]
    fn unlinked_screens_are_not_stripped() {
        let mut screen = strip_fixture();
        let before = screen.serialize().unwrap().to_vec();
        strip_for_native(&mut screen);
        assert_eq!(screen.serialize().unwrap().to_vec(), before);
        assert_eq!(native_wire_bytes(&before), before);
    }

    #[test]
    fn native_wire_bytes_keep_the_dev_marker() {
        let mut screen = strip_fixture();
        screen.set_style_table_hash("h");
        let body = screen.serialize().unwrap().to_vec();
        let out = native_wire_bytes(&[DEV_MARKER.as_slice(), &body].concat());
        let rest = out.strip_prefix(&DEV_MARKER).expect("dev marker kept");
        assert_eq!(rest, native_screen_bytes(&screen));
        assert!(rest.len() < body.len());
    }

    #[test]
    fn normalizes_class_lists() {
        assert_eq!(normalize_class_list("  b a  b "), "a b");
        assert_eq!(normalize_class_list(""), "");
    }

    #[test]
    fn a_bound_size_is_one_exclusive_group_of_cases() {
        use protobuf::AsMut as _;
        let mut node = layout_rust_proto::UINode::new();
        node.set_id("b");
        node.set_type(NodeType::Button);
        node.class_selectors_mut().push(".pill".to_string());
        let mut b = layout_rust_proto::StateBinding::new();
        b.set_field(layout_rust_proto::BindingField::Size);
        b.set_ast(ident("buttonSize"));
        node.state_bindings_mut().push(b);
        crate::builtin::add_size_class_bindings(&mut node.as_mut());
        let intent = StyleIntent::from_ui_node(node.as_view()).with_builtin_classes(node.as_view());
        // No static size class: the bound value picks it.
        assert_eq!(intent.static_classes, ["pill"]);
        let mut findings = Vec::new();
        let cases = switch_cases(
            node.as_view(),
            &intent,
            &RuleIndex::new(),
            &HashMap::new(),
            &mut findings,
        )
        .unwrap();
        let keys: Vec<&str> = cases.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                "ae-button-lg pill|",
                "ae-button-md pill|",
                "ae-button-sm pill|",
                "ae-button-xl pill|",
                "ae-button-xs pill|",
                "pill|",
            ]
        );
        assert!(findings.is_empty());
    }

    #[test]
    fn class_bindings_enumerate_like_toggles() {
        let mut node = layout_rust_proto::UINode::new();
        node.set_id("n");
        node.class_selectors_mut().push(".a".to_string());
        let mut b = layout_rust_proto::StateBinding::new();
        b.set_key("class=active");
        b.set_ast(ident("isActive"));
        node.state_bindings_mut().push(b);
        let intent = StyleIntent::from_ui_node(node.as_view());
        let mut findings = Vec::new();
        let cases = switch_cases(
            node.as_view(),
            &intent,
            &RuleIndex::new(),
            &HashMap::new(),
            &mut findings,
        )
        .unwrap();
        let keys: Vec<&str> = cases.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, vec!["a|", "a active|"]);
        assert!(findings.is_empty());
    }

    #[test]
    fn stamps_binding_phases() {
        use aether_style_kv::{STYLE_PHASE_LAYOUT, STYLE_PHASE_PAINT, STYLE_PHASE_TEXT};
        let bind = |key: &str| {
            let mut b = layout_rust_proto::StateBinding::new();
            b.set_key(key);
            b.set_ast(ident("x"));
            b
        };
        let mut root = layout_rust_proto::UINode::new();
        root.set_type(layout_rust_proto::NodeType::Box);
        for key in ["class=active", "aria-selected", "conditional_render", "title"] {
            root.state_bindings_mut().push(bind(key));
        }
        // A stale stamp from an earlier link is replaced, or cleared for an unknown key.
        root.state_bindings_mut().get_mut(3).unwrap().set_phases(4);
        let mut text = layout_rust_proto::UINode::new();
        text.set_type(layout_rust_proto::NodeType::Text);
        text.state_bindings_mut().push(bind("value"));
        root.children_mut().push(text);
        let mut table = TableBuilder::new();
        link_tree(root.as_mut(), &RuleIndex::new(), &LinkOptions::CSS, &mut table);
        let phases: Vec<Option<u32>> =
            root.state_bindings().iter().map(|b| b.has_phases().then(|| b.phases())).collect();
        // A structural binding costs every phase, which is what an unstamped one means.
        assert_eq!(phases, vec![Some(0), Some(u32::from(STYLE_PHASE_PAINT)), None, None]);
        let child = root.children().get(0).unwrap();
        assert_eq!(
            child.state_bindings().get(0).unwrap().phases(),
            u32::from(STYLE_PHASE_LAYOUT | STYLE_PHASE_TEXT)
        );
    }

    fn vocab() -> BTreeSet<String> {
        ["btn-primary", "btn-ghost", "card", "icon-lg", "x-small-y"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    fn lists(e: &Expr) -> Result<Vec<String>, String> {
        class_expr_lists(e.as_view(), vocab).map(|l| l.into_iter().collect())
    }

    #[test]
    fn bounds_a_known_prefix_by_the_stylesheet_classes() {
        // "card btn-" + variant
        let e = call("_+_", vec![s("card btn-"), ident("variant")]);
        assert_eq!(lists(&e).unwrap(), vec!["card", "card btn-ghost", "card btn-primary"]);
        // "x-" + size + "-y"
        let e = call("_+_", vec![call("_+_", vec![s("x-"), ident("size")]), s("-y")]);
        assert_eq!(lists(&e).unwrap(), vec!["", "x-small-y"]);
    }

    #[test]
    fn follows_logical_operators() {
        // (on && "card") + " icon-lg"
        let e = call("_+_", vec![call("_&&_", vec![ident("on"), s("card")]), s(" icon-lg")]);
        assert_eq!(lists(&e).unwrap(), vec!["card icon-lg", "icon-lg"]);
    }

    #[test]
    fn reports_values_it_cannot_bound() {
        assert!(lists(&ident("className")).is_err());
        assert!(lists(&call("_+_", vec![s("card "), ident("extra")])).is_err());
        assert_eq!(
            lists(&call("_?_:_", vec![ident("c"), s("a"), s("b")])).unwrap(),
            vec!["a", "b"]
        );
    }

    fn color_override(cond: Expr) -> StyleOverride {
        let mut o = StyleOverride::new();
        o.set_field(layout_rust_proto::StyleField::Color);
        o.set_value(call("_?_:_", vec![cond, s("#999999"), s("#111111")]));
        o
    }

    #[test]
    fn enumerable_overrides_become_switch_cases() {
        let mut child = layout_rust_proto::UINode::new();
        child.set_id("t");
        child.style_overrides_mut().push(color_override(ident("done")));
        let mut computed = StyleOverride::new();
        computed.set_field(layout_rust_proto::StyleField::Opacity);
        computed.set_value(ident("fade"));
        child.style_overrides_mut().push(computed);
        let mut root = layout_rust_proto::UINode::new();
        root.set_id("r");
        root.children_mut().push(child);
        let mut screen = UIScreen::new();
        screen.set_root(root);

        let mut table = TableBuilder::new();
        for _ in 0..2 {
            // Linking twice gives the same screen: the second link starts from the compiler's
            // output.
            let findings =
                link_tree(screen.root_mut(), &RuleIndex::new(), &LinkOptions::CSS, &mut table);
            assert!(findings.is_empty(), "{findings:?}");
        }
        let child = screen.root().children().get(0).unwrap();
        let keys: Vec<String> =
            child.style_switch().cases().iter().map(|c| c.key().to_string()).collect();
        assert_eq!(keys, vec!["|", "__ae_v0|"]);
        let bindings: Vec<String> =
            child.state_bindings().iter().map(|b| b.key().to_string()).collect();
        assert_eq!(bindings, vec!["class=__ae_v0"]);
        assert!(child.style_overrides().get(0).unwrap().enumerated());
        assert!(!child.style_overrides().get(1).unwrap().enumerated());
        let built = table.finish();
        let color = |case: usize| {
            let id = child.style_switch().cases().get(case).unwrap().style();
            materialize(&built, id, 0).unwrap().text_style().color().argb()
        };
        assert_eq!(color(0), 0xFF11_1111);
        assert_eq!(color(1), 0xFF99_9999);

        screen.set_style_table_hash("h");
        strip_for_native(&mut screen);
        let child = screen.root().children().get(0).unwrap();
        assert_eq!(child.style_overrides().len(), 1, "only the computed override ships");
        assert_eq!(
            child.style_overrides().get(0).unwrap().field(),
            layout_rust_proto::StyleField::Opacity
        );
    }

    #[test]
    fn style_input_classes_are_not_bound_classes() {
        let mut node = layout_rust_proto::UINode::new();
        let mut b = layout_rust_proto::StateBinding::new();
        b.set_key("class=__ae_v0");
        node.state_bindings_mut().push(b);
        assert!(bound_classes(node.as_view()).is_empty());
    }

    #[test]
    fn known_switch_classes_drop_unlisted_names() {
        let keys = ["card btn-primary|", "card|disabled"];
        assert_eq!(
            known_switch_classes(["card .btn-other icon-lg", "btn-primary"], &keys),
            vec!["card", "btn-primary"]
        );
    }

    fn padding_class(name: &str, media: &str, px: f32) -> layout_rust_proto::StyleClass {
        let mut c = layout_rust_proto::StyleClass::new();
        c.set_class_name(name);
        c.set_media(media);
        let mut ls = layout_rust_proto::LayoutStyle::new();
        aether_style_kv::apply_layout_style_kv_owned(
            &mut ls,
            "padding",
            &format!("{px}px"),
            aether_style_kv::UntypedPolicy::Store,
        );
        c.set_base_style(ls);
        c
    }

    /// A run's classes resolve into its `style` wherever the run lives: the node's own runs, its
    /// truncation indicator's, and a rich text component's style; the native wire drops them.
    #[test]
    fn run_classes_resolve_on_indicator_and_rich_text_component_runs() {
        let mut index = RuleIndex::new();
        let mut em = layout_rust_proto::StyleClass::new();
        em.set_class_name("em");
        let mut ls = layout_rust_proto::LayoutStyle::new();
        ls.text_style_mut().set_font_weight(700);
        em.set_base_style(ls);
        index.add_class(em, layout_rust_proto::Layer::App, "t");
        let run = || {
            let mut run = layout_rust_proto::StyledRun::new();
            run.class_selectors_mut().push("em");
            run
        };
        let mut node = layout_rust_proto::UINode::new();
        node.set_id("n");
        node.styled_runs_mut().push(run());
        node.truncation_indicator_mut().set_text("more");
        node.truncation_indicator_mut().styled_runs_mut().push(run());
        let mut component = layout_rust_proto::RichTextComponent::new();
        component.set_tag("b");
        component.set_style(run());
        node.rich_text_components_mut().push(component);
        let mut screen = UIScreen::new();
        screen.set_root(node);

        let mut table = TableBuilder::new();
        link_tree(screen.root_mut(), &index, &LinkOptions::CSS, &mut table);
        let built = table.finish();
        let weight = |id: u32| materialize(&built, id, 0).unwrap().text_style().font_weight();
        let root = screen.root();
        assert_eq!(weight(root.styled_runs().get(0).unwrap().style()), 700);
        assert_eq!(weight(root.truncation_indicator().styled_runs().get(0).unwrap().style()), 700);
        assert_eq!(weight(root.rich_text_components().get(0).unwrap().style().style()), 700);

        screen.set_style_table_hash("h");
        strip_for_native(&mut screen);
        let root = screen.root();
        assert!(root
            .truncation_indicator()
            .styled_runs()
            .get(0)
            .unwrap()
            .class_selectors()
            .is_empty());
        assert!(root.rich_text_components().get(0).unwrap().style().class_selectors().is_empty());
    }

    #[test]
    fn media_rules_become_switch_cases() {
        let mut index = RuleIndex::new();
        index.add_class(padding_class("card", "", 8.0), layout_rust_proto::Layer::App, "t");
        index.add_class(
            padding_class("card", "(min-width:600px)", 16.0),
            layout_rust_proto::Layer::App,
            "t",
        );
        index.add_class(
            padding_class("card", "(min-width:900px)", 24.0),
            layout_rust_proto::Layer::App,
            "t",
        );
        // A web-only query never holds on mobile and adds no case.
        index.add_class(padding_class("card", "print", 0.0), layout_rust_proto::Layer::App, "t");
        let mut child = layout_rust_proto::UINode::new();
        child.set_id("c");
        child.class_selectors_mut().push(".card".to_string());
        let mut plain = layout_rust_proto::UINode::new();
        plain.set_id("p");
        let mut root = layout_rust_proto::UINode::new();
        root.set_id("r");
        root.children_mut().push(child);
        root.children_mut().push(plain);
        let mut screen = ScreenBytes { dev_marker: false, screen: UIScreen::new() };
        screen.screen.set_root(root);

        let mut table = TableBuilder::new();
        for _ in 0..2 {
            let findings = screen.link(&index, &mut table);
            assert!(findings.is_empty(), "{findings:?}");
        }
        let screen = screen.screen;
        let child = screen.root().children().get(0).unwrap();
        let keys: Vec<String> =
            child.style_switch().cases().iter().map(|c| c.key().to_string()).collect();
        assert_eq!(keys, vec!["card|", "__ae_m0 card|", "__ae_m0 __ae_m1 card|"]);
        let bindings: Vec<(String, String)> = child
            .state_bindings()
            .iter()
            .map(|b| (b.key().to_string(), b.ast().ident_expr().name().to_string()))
            .collect();
        let k600 = aether_style_kv::media::media_query_state_key("(min-width: 600px)");
        let k900 = aether_style_kv::media::media_query_state_key("(min-width: 900px)");
        assert_eq!(
            bindings,
            vec![
                ("class=__ae_m0".to_string(), k600.clone()),
                ("class=__ae_m1".to_string(), k900.clone())
            ]
        );
        let built = table.finish();
        let padding = |id: u32| materialize(&built, id, 0).unwrap().padding().top().dp();
        let cases: Vec<f32> =
            child.style_switch().cases().iter().map(|c| padding(c.style())).collect();
        assert_eq!(cases, vec![8.0, 16.0, 24.0]);
        assert_eq!(padding(child.style()), 8.0, "the base style has no media rule");
        assert!(!screen.root().children().get(1).unwrap().has_style_switch());
        let registered: Vec<(String, String)> = screen
            .media_queries()
            .iter()
            .map(|m| (m.key().to_string(), m.query().to_string()))
            .collect();
        assert_eq!(
            registered,
            vec![(k600, "(min-width:600px)".to_string()), (k900, "(min-width:900px)".to_string())]
        );
    }

    #[test]
    fn screen_bytes_parse_rejects_empty_and_rootless_payloads() {
        assert!(ScreenBytes::parse(&[]).is_none());
        assert!(ScreenBytes::parse(&DEV_MARKER).is_none());
        let mut rootless = UIScreen::new();
        rootless.set_style_table_hash("8786f309929ef440");
        assert!(ScreenBytes::parse(&rootless.serialize().unwrap()).is_none());
    }
}

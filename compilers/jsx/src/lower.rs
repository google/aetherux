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

//! The JSX compiler: one `.tsx` screen in, one serialized `UIScreen` out.
//!
//! The pipeline, in order:
//!
//! 1. **Parse** with oxc as TSX. Parse errors are reported as AE1001 and end the compile.
//! 2. **Bound the input** (`limits.rs`): one visitor pass caps JSX nesting at 100 and any other
//!    syntax at 256 (AE1056) before a recursive pass runs. The whole compile runs on a 64 MiB
//!    thread (`on_compile_thread`).
//! 3. **Resolve names** with `oxc_semantic`, so that an identifier inside a JSX expression is known
//!    to be a module binding, a component-body local or unbound -- the distinction that decides
//!    whether a lifted expression can reach its value at all.
//! 4. **One statement pass** over the module (`compile_program_with_sink`): imports (component
//!    files are parsed and their components registered), the default-exported screen function,
//!    helper functions and module constants, `StyleSheet.create` tables, screen metadata, and the
//!    per-expression diagnostics.
//! 5. **Lower** the screen function (`compile_screen_root`). Its hooks (`useState`, `useQuery`,
//!    `useMedia`, ...) populate the screen's state, resources and media queries; its return
//!    expression is lowered recursively into `UINode` messages (`lower_jsx_expression` and
//!    friends). Components are inlined at their call sites, with their props bound as compile-time
//!    values (`BoundValue`) and, for props that are expressions, as substitution frames for CEL
//!    lowering. A component that reaches itself is AE1057; inlining and the inlined tree are each
//!    bounded at 100 levels, and the tree at `MAX_SUBSTITUTION_NODES` nodes once markup constants
//!    and props are copied into it (AE1056). The tree is built top-down and in place
//!    (`lower/tree.rs`): a node is added to its parent's `children` the moment the lowering knows
//!    it renders one, and filled where it lies -- never built detached and copied in afterwards,
//!    which is what attaching an owned message costs under the C++ kernel.
//! 6. **Expressions** inside JSX lower to CEL `Expr` messages (`expr/lower.rs`), which every client
//!    evaluates natively; props and constants are substituted transitively under a per-compile
//!    budget (AE1056). Event handlers become `Action`s carrying exactly one encoding: typed
//!    commands when the whole handler lowers, otherwise (scripting enabled) a script; a handler
//!    that comes to nothing gets no Action. The two encodings are the two arms of `ActionPayload`,
//!    so an Action can carry only one. Helper functions that expressions reach are folded into a
//!    script module when scripting is enabled. `CompilerProfile` decides how much of the
//!    unsupported surface aborts the compile: `permissive` on fatal diagnostics only, `parity` on
//!    errors, `strict` on warnings.
//! 7. **Serialize**, in canonical wire form (`protocol/wire`: map entries sorted by key, fields in
//!    number order, the same bytes under either protobuf kernel). The wire format's own nesting
//!    limit of 100 messages is enforced by the encoders -- the kernel's own under upb, the
//!    canonical re-encode under C++, which serializes any depth -- and either refusal is reported
//!    as AE1056.
//!
//! [`crate::compile`] drives all of this -- a [`Source`], a resolver, the
//! [`CompileOptions`] and the [`DiagnosticSink`] every finding goes to --
//! and [`crate::compile_str`] is its one convenience wrapper.
//!
//! The output depends only on the source files: no process-global state
//! reaches the wire, and `tests/route_goldens_test.rs` pins that every
//! corpus screen recompiles to the same bytes in-process, in a fresh
//! process and from a relocated checkout. The bytes are canonical because
//! the finished screen is re-encoded through `aether_wire::Canonical`; the
//! kernels' own `serialize()` orders map entries by hash and would not be.
//!
//! The one-page map of all of this -- tiers, trust, limits, known gaps, how
//! to run the goldens and the benchmark -- is `compilers/jsx/README.md`.

use crate::expr::frames::{
    follow, lookup, BodyId, Bound, BoundValue, Frame, FrameBinding, FrameId, View,
};
use crate::expr::lower::{
    arrow_return_or_single_expr, arrow_return_value, arrow_statements, as_exact_i64, cel_and,
    cel_binary, cel_int, cel_not, cel_number, cel_string, cel_ternary, cel_unary, ident_expr,
};
use crate::expr::lower::{event_root_for_trigger, handler_event_params};
use crate::expr::lower::{
    unknown_expr, HelperDef, LowerBudget, LowerCtx, LowerError, LowerOverflow, Named, Resolve,
    ResolvedHelper, MAX_LOWER_DEPTH, MAX_LOWER_NODES,
};
use crate::limits;
use crate::prescan;
use aether_web_ssr::constants::*;
use aether_web_ssr::{
    AetherDiagnostic, CompilerProfile, DiagnosticCode, DiagnosticSeverity, DiagnosticSink,
    LineIndex, SourceSpan,
};
use aether_wire::Canonical;
use oxc_allocator::{Allocator, CloneIn};
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_parser::Parser;
use oxc_semantic::{ScopeId, SymbolId};
use oxc_span::{GetSpan, SourceType, Span, SPAN};
use oxc_syntax::number::NumberBase;
use protobuf::{AsView, CopyFrom};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use expr_rust_proto::{Constant as ProtoConstant, Expr as ProtoExpr};
use layout_rust_proto::camera_params::{Action as CameraAction, Facing as CameraFacing};
use layout_rust_proto::clipboard_params::Action as ClipboardAction;
use layout_rust_proto::dialog_params::DialogType;
use layout_rust_proto::MatchMode as FilterMatchMode;
use layout_rust_proto::{
    CameraParams, ClipboardParams, Command, CommandType, CrossOriginMode, DialogParams,
    FetchPriority, HapticParams, HapticPattern, InputType, LiteralValue, LoadingStrategy,
    MediaCommand, MediaControlParams, MediaPreload, NavigateParams, NodeType, PrefetchStrategy,
    ReferrerPolicy, ScreenTransition, ScrollIntoViewParams, ScrollNodeParams, SemanticTag,
    SerializeFormParams, SetMetadataParams, SetStateParams, ShareFile, ShareParams, StateBinding,
    SvgElementMut, SvgElementType, SvgStrokeLinecap, SvgStrokeLinejoin, TargetContext,
    TextCapitalization, ToggleClassParams, UINode, UINodeMut, UINodeView, UIScreen, ValueBound,
};

#[cfg(test)]
use crate::driver::{compile, compile_str, Source};
use crate::driver::{
    nesting_limit_diagnostic, parse_error_diagnostic, source_limit_diagnostic, CompileError,
    CompileOptions, Phase, PhaseClock, Trust,
};
use crate::expr::lower::oxc_expr_to_proto_cel;
#[cfg(test)]
use crate::resolver::MemoryFileResolver;
use crate::resolver::{
    confined_candidates, find_first_confined_candidate, import_root, is_within,
    normalize_lexically, FileResolver,
};

use aether_common::base62::encode_base62 as base62_encode;

// `is_web_only_style_key` lives in `aether_style_kv` so the JSX compiler, the
// CSS transcoder and the mobile core lower style values identically.
use aether_style_kv::is_web_only_style_key;
use aether_style_kv::{StyleKvOutcome, UntypedPolicy};

/// A folded JSON value as the `LiteralValue` the wire carries: the shared
/// encoder (`protocol:aether_literal_json`, see
/// `conformance/STATE_SEMANTICS.md`), so a list or an object is a native
/// `list_value` / `struct_value` and never JSON text in `string_value`, an
/// integer stays an `int_value` and any other number a `double_value`. A
/// top-level `null` is the empty (unset) value, which every client reads as
/// null -- what the compiler has always shipped for it.
pub(crate) fn json_to_literal_value(val: &serde_json::Value) -> LiteralValue {
    match val {
        serde_json::Value::Null => LiteralValue::new(),
        other => aether_literal_json::json_to_literal_value(other),
    }
}

#[derive(Copy, Clone, Default)]
pub struct CalleePath<'e> {
    pub parts: [&'e str; 8],
    pub len: usize,
}

impl<'e> CalleePath<'e> {
    #[inline(always)]
    pub fn as_slice(&self) -> &[&'e str] {
        &self.parts[..self.len]
    }
}

impl<'e> std::ops::Deref for CalleePath<'e> {
    type Target = [&'e str];

    #[inline(always)]
    fn deref(&self) -> &[&'e str] {
        &self.parts[..self.len]
    }
}

/// Collects every name the module binds anywhere: `const`/`let`/`var`
/// declarators including destructuring patterns, function and class
/// declarations, function parameters, import specifiers and `catch` bindings.
///
/// This is deliberately scope-*insensitive*. It answers "does this module bind
/// this name anywhere?", which is a superset of "is this name in scope at this
/// particular reference". AE1050 uses it only to *suppress* itself, so the
/// superset means the diagnostic can be too quiet but can never invent a
/// finding for a name the developer legitimately declared. A migration warning
/// that cries wolf gets switched off; one that occasionally stays quiet gets
/// fixed by the next person who hits it.
#[derive(Default)]
struct DeclaredNameCollector {
    names: HashSet<String>,
}

impl<'a> oxc_ast_visit::Visit<'a> for DeclaredNameCollector {
    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.names.insert(it.name.to_string());
    }
}

/// How an input's change handler stores the event's value into state (see
/// [`Lowerer::two_way_binding_key`]).
enum TwoWayBinding {
    /// Storing the value is all the handler does: the binding *is* the
    /// handler, and no action is emitted for it.
    Whole(String),
    /// The handler stores the value first and then does more: the binding
    /// is kept, and the handler is emitted as an ordinary action as well.
    Leading(String),
}

/// One binding expression the CEL lowerer refused. `span` is the offending
/// syntax; `use_site` is the whole binding expression it was reached from,
/// which is the location reported when the offending syntax lies elsewhere
/// (it came in through a prop or a module constant).
struct UnsupportedExpression {
    what: String,
    span: Span,
    use_site: Span,
    file: PathBuf,
    /// The rewrite to suggest, when one means the same on every client.
    fix: Option<String>,
}

/// One construct the script emitter could not rewrite: source it had to copy
/// verbatim over a name it rewrites elsewhere, a write to a value that only
/// exists as a store read, or TypeScript-only syntax. Reported as AE2106
/// when the program is finished, in the module it was made in.
struct ScriptFallback {
    module: ModuleId,
    message: String,
    span: Span,
}

/// What the script tier rewrites a free name into.
#[derive(Clone, Copy)]
enum ScriptRole {
    /// A prop or component constant, replaced by the expression it is bound to.
    BoundValue,
    /// A `useState` value, a hook alias (storage, resources, experiments,
    /// media...) or a resource `refetch`, read through the store
    /// (`Aether.read`).
    StateValue,
    /// A state setter: a `const` of the module, `Aether.write` in a handler.
    StateSetter,
}

impl ScriptRole {
    fn describe(self) -> &'static str {
        match self {
            ScriptRole::BoundValue => "a prop or component constant the compiler substitutes",
            ScriptRole::StateValue => "a state value the script reads through the store",
            ScriptRole::StateSetter => "a state setter",
        }
    }
}

/// Why an import specifier bound no component.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum UnresolvedReason {
    /// The module declares the function but does not export it.
    Private,
    /// The module exports the name, but not as a function declaration.
    NotAFunction,
    /// The module exports nothing by that name.
    Missing,
}

/// An import specifier of a module that parsed, naming nothing the module
/// exports as a function declaration.
#[derive(Clone, Debug)]
struct UnresolvedImport {
    /// The name as written in the module (`default` for a default import).
    imported: String,
    /// The import source as this file wrote it, e.g. `./Header`.
    source: String,
    reason: UnresolvedReason,
}

/// A function an imported module declares, and how this file could reach it.
#[derive(Clone)]
struct ModuleName<'a> {
    func: &'a Function<'a>,
    /// The module that declares it: with `func`, its identity.
    module: ModuleId,
    /// The import source as this file wrote it, e.g. `./Header`.
    source: &'a str,
    /// Whether it is the module's default export.
    is_default: bool,
    /// The name it is exported under, if any.
    exported_as: Option<&'a str>,
}

/// One compile of one route file. Built and driven only by [`compile`].
/// Its state is grouped by concern; each group says what it holds and which
/// module writes it.
pub(crate) struct Lowerer<'a> {
    allocator: &'a Allocator,
    /// The options this compile runs under.
    opts: Settings,
    /// The module graph -- the route and every file its imports reached --
    /// and the resolver that reads it (`lower/modules.rs`, plan item 3.1).
    graph: ModuleGraph<'a>,
    /// Where the walk is: the module being compiled, the components being
    /// inlined, the handler being lowered.
    walk: Walk<'a>,
    /// The scope frames a name resolves through, the bodies they belong to
    /// and the view into them (`lower/props.rs`, plan item 3.4).
    scope: Scope<'a>,
    /// Running counts against [`limits`], and where each ran out.
    budget: Budgets,
    /// What the audits run when the program is finished report and read
    /// (`lower/validate.rs`).
    audit: Audit,
    /// The initial state the route ships with (`lower/hooks.rs`).
    state: StateSeeds<'a>,
    /// The functions hoisted into the script module (`lower/components.rs`).
    helpers: Helpers<'a>,
    /// Which functions are components rather than helpers
    /// (`lower/components.rs`, plan item 1.14).
    components: Components<'a>,
    /// The style sheets in sight (`lower/styles.rs`).
    styles: Styles<'a>,
    /// Default-locale i18n message catalog and referenced screen messages
    /// (`lower/i18n.rs`, Milestone 5.5).
    pub(super) i18n: RefCell<I18nCatalogState>,
    /// The `endpoints` section of `aether_app_config.json`, read on the
    /// first server action (`lower/endpoints.rs`).
    endpoints: endpoints::EndpointsState,
    /// The screen's agent tools and MCP App embeds being declared
    /// (`lower/agents.rs`).
    agents: agents::AgentState,
    /// Where every finding goes the moment it is made. The driver owns the
    /// sink and reads it once the compiler is dropped; nothing is buffered in
    /// between, so the sink's cap and eviction apply as findings arrive.
    sink: &'a mut DiagnosticSink,
    /// The output, built in place from the root down (`lower/tree.rs`).
    screen: UIScreen,
    /// Custom component types observed on emitted `UINode`s during initial
    /// tree construction (eliminates post-lowering `collect_custom_types_from_node` walk).
    emitted_custom_types: Vec<String>,
    /// Identifier words observed on emitted `UINode`s, expressions, and actions
    /// during initial tree construction when `opts.scripting` is enabled
    /// (eliminates `format!("{:?}\n{:?}", self.screen, root_node)`).
    outside_words: RefCell<HashSet<String>>,
    /// SSR pre-pass metadata collected during initial `UINode` emission so
    /// [`aether_web_ssr`] can transcode in a single pass with zero pre-traversals.
    pub(crate) prepass: aether_web_ssr::ScreenPrepassMeta,
    /// Zero-allocation side-table mapping sequential `UINode` IDs back to TSX
    /// source offsets and component inlining call frames.
    pub(crate) span_table: crate::span_table::CompactSpanTable,
    /// Whether `CompiledScreen` should retain module source strings inside
    /// `span_table.modules` after lowering (`true` for `compile_screen`, `false`
    /// for `compile`).
    pub(crate) keep_module_sources: bool,
    /// Charges each phase of [`Self::compile_program`] with the time it took,
    /// when the caller asked ([`compile_with_timings`]). `None` for every
    /// other compile: one untaken branch per phase boundary.
    pub(crate) phase_clock: Option<PhaseClock>,
}

/// The [`CompileOptions`] a compile reads after construction.
struct Settings {
    /// Whether the source is the app's own code. Untrusted code scripts like
    /// any other -- the clients run its script sandboxed -- but runs at most
    /// [`SECURITY_MAX_ACTION_BATCH_UNTRUSTED`] commands per trigger, nested
    /// combinators included.
    trusted: bool,
    profile: CompilerProfile,
    /// Whether helpers and handlers the typed lowering cannot express may be
    /// emitted as script: `opts.scripting`, the app config's setting, for
    /// every route whatever its trust.
    scripting: bool,
    /// Where the image-metadata manifest is looked for; see
    /// [`CompileOptions::resolve_dir`].
    resolve_dir: Option<PathBuf>,
    /// [`CompileOptions::component_libraries`].
    component_libraries: Vec<String>,
    /// App `icons` configuration (`material` & `custom`).
    icons_config: aether_common::icons_config::IconsConfig,
}

/// Where the walk is.
#[derive(Clone)]
pub(super) struct RepeaterItemScope {
    pub(super) item_var: String,
    pub(super) index_var: String,
    pub(super) items_state_key: String,
}

struct Walk<'a> {
    /// The module whose code is being compiled: the route, or the module of
    /// the component being inlined. Its path is `file_path`, its scope is
    /// where a tag or a name resolves, its line index is behind every span
    /// reported meanwhile.
    module: ModuleId,
    /// `module`'s path, as every diagnostic names it.
    file_path: PathBuf,
    /// The components being inlined on the current path, outermost first,
    /// each with the tag it was reached through and the module that declares
    /// it. A component already on the stack is a recursive component:
    /// inlining has no base case, so it is a build error rather than an
    /// endless expansion. A component is `(module, function)`, not the
    /// function alone: two byte-identical files share one cached parse, so
    /// their functions are one pointer (round 3 #11).
    inline_stack: Vec<(&'a str, ModuleId, &'a Function<'a>)>,
    /// Every component of an imported module inlined so far, once each, in
    /// the order first reached. The AE1051 audit reads their JSX after the
    /// route's, in their own modules; a component of the same file that is
    /// never rendered is not audited.
    inlined: Vec<(ModuleId, &'a Function<'a>)>,
    /// The spans of the route's own component bodies lowered so far. The
    /// AE1051 audit reads the whole route, so a local of a route component
    /// that is never rendered -- whose JSX is never lifted at all -- is not
    /// reported, matching what `inlined` gives an imported module.
    lowered_route_bodies: Vec<Span>,
    /// While an event handler is being lowered, the names its first
    /// parameter binds with the `$event` path each denotes; `None` outside
    /// a handler. The expression lowerer resolves those names -- and only
    /// those -- to the event, so a handler's `e`, `evt` or `{ target }` is
    /// the event and a filter callback's `e` inside it is not.
    handler_event: Option<Vec<(&'a str, String)>>,
    /// Whether a `<form>` is open above the element being lowered: a
    /// `<Button>` inside one submits it.
    inside_form: bool,
    /// While a `StatusBar`/`Slot`'s own attributes lower
    /// (never its subtree's): they go to `component_props` as a custom
    /// component's do (`Lowerer::takes_component_props`).
    component_props_element: bool,
    /// How many auto ids (`n_<6 base62 chars>`) have been handed out so far;
    /// the only writer is [`Self::assign_next_node_id`].
    node_ids: usize,
    /// While a typed handler is being lowered, each state key it reads
    /// after a setter wrote it, with the scratch key its value at the start
    /// of the handler was copied into (`lower/snapshot.rs`): a read of the
    /// value resolves to the scratch key from the statement after the first
    /// write on, as a React render closure would read it.
    snapshots: Vec<(String, String)>,
    /// The instance path of each component on `inline_stack`, parallel to
    /// it: `Card_0`, then `Card_0__Toggle_1` for the second `<Toggle>` that
    /// card renders. An inlined component's `useState`-family keys are
    /// scoped under it (`lower/hooks.rs`, `record_state`), so two
    /// instances of one component keep two states.
    instances: Vec<String>,
    /// How many times each tag has been inlined under each instance path
    /// (`""` for the screen's own body): the `N` of the next `Tag_N`.
    instance_counts: HashMap<(String, &'a str), usize>,
    /// Nesting depth inside a runtime repeater template (`.map(...)` or
    /// `renderItem`), so `useState`-family hooks declared inside an inlined
    /// child component can auto-scope per row key or warn that state is shared
    /// across all repeater items (`AE1090`).
    in_repeater: usize,
    /// Per-row `String(key)` CEL expressions for each enclosing keyed repeater.
    repeater_keys: Vec<ProtoExpr>,
    /// Active repeater scopes for primitive-field inference.
    repeater_items: Vec<RepeaterItemScope>,
    /// The render conditions in force where the walk is (`{c && <X/>}`, a
    /// ternary's branch, a registry entry, a component's guarded `return`,
    /// a closed `Dialog` / `Drawer`), outermost first. A component inlined
    /// while it is non-empty mounts and unmounts as they change, rather than
    /// with the route.
    guard_stack: Vec<ProtoExpr>,
    /// The component bodies being lowered, innermost last, as lifecycle
    /// scope candidates (`lower/lifecycle.rs`).
    scope_frames: Vec<ScopeFrame>,
    /// While lowering an `<Input>` element's attributes, the compiled CEL
    /// validity predicate derived from its HTML5 validation attributes
    /// (static `required` and `pattern` on a text-like input), so
    /// `e.target.checkValidity()` inside
    /// `onChange` / `onBlur` lowers directly to that CEL expression; `None`
    /// for an input whose constraints are not modeled.
    input_validity: Option<ProtoExpr>,
    /// A text control's `value={...}`, while its attributes lower (`text_control_value`).
    control_value: Option<&'a Expression<'a>>,
    /// While lowering a `<form>` element's attributes, whether submitting
    /// it would navigate natively (an `action` attribute, or a spread that
    /// may carry one): its `preventDefault`-only `onSubmit` is then not a
    /// no-op.
    form_has_native_action: bool,
    element_drag_axis_mask: u8,
    /// While an `onKeyDown` handler is being lowered: its typed commands
    /// run on Enter only, so it must be guarded by exactly that.
    enter_key_trigger: bool,
    /// While an `onOpenChange` handler is being lowered: a bare state setter
    /// (`onOpenChange={setIsOpen}`) lowers directly to `SetState(key, $event.value)`.
    open_change_trigger: bool,
    /// The `$event` path the trigger being lowered hands its handler as
    /// the first argument ([`event_root_for_trigger`]).
    event_root: &'static str,
    /// Local `const` bindings accumulated while lowering a multi-statement
    /// handler block, resolved as inline CEL sub-expressions by subsequent
    /// statements in the same block.
    handler_cel_locals: Vec<(String, ProtoExpr)>,
    /// While lowering a block-bodied `useState` updater (`setX(prev => { ... })`),
    /// holds `(param_name, state_key)` so `return <expr>;` statements lower to
    /// `SetState` writes on `state_key`.
    updater_return_target: Option<(Option<String>, String)>,
    /// Stack of helpers currently being inlined in command lowering, keyed
    /// `<module index>:<declared name>` (`<module index>:@<offset>` for an
    /// object-literal member), guarding against mutual or direct recursion.
    inlining_helpers: Vec<String>,
    /// Whether an action's command list is currently being lowered
    /// (`jsx_expr_to_typed_commands`).
    in_command_lowering: bool,
    /// Whether the statement list being lowered is the last thing its event
    /// handler runs: nothing of the handler runs after it, at any level. A
    /// `confirm()` guard parks the rest of its list in the dialog's
    /// continuations (`lower/continuations.rs`), which run after the answer
    /// while the handler's own list goes on; that is the handler's order
    /// only when nothing follows. False outside a handler.
    handler_tail: bool,
    /// The `confirm()` answers a continuation is being lowered under
    /// (`lower/continuations.rs`), innermost last.
    confirm_answers: Vec<continuations::ConfirmAnswer<'a>>,
    /// The `try` whose block is being lowered, until its `await` takes the
    /// `catch`, `finally` and the rest into its continuations
    /// (`lower/try_catch.rs`).
    pending_try: Option<try_catch::PendingTry<'a>>,
    /// Nesting depth of imperative loop bodies currently being lowered.
    in_loop_body: usize,
    /// Whether the current loop body encountered a `break` statement.
    loop_saw_break: bool,
    /// Whether the current loop body encountered a `continue` statement.
    loop_saw_continue: bool,
    /// Monotonic counter for unique loop comprehension variable names.
    loop_comp_counter: usize,
    /// Stack of custom hooks (`use*`) currently being inlined at compile time,
    /// guarding against direct or mutual recursion (`AE1057`).
    inlining_hooks: Vec<(ModuleId, String)>,
    /// `(ModuleId, Span)` of top-level or component-local custom hook statements
    /// inlined at compile time so they are omitted from `script_module`.
    inlined_custom_hooks: HashSet<(ModuleId, Span)>,
    /// Current `UINode` emission depth (1-based for the root node).
    emit_depth: u32,
    /// Current 1-based component inlining frame index in `span_table.frames`
    /// (`0` = root screen component).
    inline_frame: u16,
    /// Source span of the JSX construct currently allocating a `UINode`.
    current_span: Span,
    /// Tag kind (`TAG_KIND_*`) of the JSX construct currently allocating a `UINode`.
    current_tag_kind: u16,
}

/// Running counts against [`limits`], and where each ran out. The lowering
/// budget and its overflow are interior (`Cell`): the binding tier lowers
/// through `&self` -- [`Self::try_to_proto_cel_in`] hands the compiler to
/// [`LowerCtx`] as its [`Resolve`] -- so what it charges cannot be `&mut`.
#[derive(Default)]
struct Budgets {
    /// Depth of the output node being built, counting every element and
    /// fragment on the path from the root *after* component inlining. The
    /// pre-pass in [`limits`] bounds what one file may nest; this bounds what
    /// the inlined tree may, against the same limit.
    output_depth: u32,
    /// Elements and fragments built so far for this screen, after component
    /// inlining and markup substitution; bounded by
    /// [`limits::MAX_SUBSTITUTION_NODES`] at the same chokepoint as the depth.
    output_nodes: u32,
    /// Node count and overflow record for every CEL lowering of this compile.
    lower: LowerBudget,
    /// The expression whose lowering exhausted `lower` -- past
    /// [`MAX_LOWER_DEPTH`] (in practice a cycle between constants) or past
    /// [`MAX_LOWER_NODES`] (a value copied into too many places). Neither can
    /// fail where it happens, so it is recorded here and turned into a fatal
    /// diagnostic when the program is finished.
    lower_overflow: Cell<Option<Span>>,
    /// The AST nodes the screen's scripts have expanded to so far, handler
    /// payloads and the module together, against [`limits::MAX_SCRIPT_NODES`].
    script_nodes: u32,
    /// Where the script fold's node budget ([`limits::MAX_SCRIPT_NODES`])
    /// ran out, if it did: the module and span of the node that crossed it,
    /// reported as fatal when the program is finished.
    script_overflow: Option<(ModuleId, Span)>,
    /// `warning[AE1079]` for each expression that lowered a component-wise
    /// `new Date(y, m, ...)` to CEL, built where the lowering happened
    /// (its span indexes the module current then) and pushed, once each,
    /// when the program is finished.
    component_dates: RefCell<Vec<AetherDiagnostic>>,
    /// Structural fingerprint -> `(ModuleId, Span)` for deep lowered CEL
    /// expressions (`wire_depth >= 16`) so `AE1056` points to the offending
    /// source expression if canonical serialization overflows.
    expr_spans: RefCell<HashMap<u64, (ModuleId, Span)>>,
}

/// A JavaScript number as JSON: an integer when it is one that fits in `i64`,
/// else a double (non-finite values have no JSON form and become null).
fn json_number(value: f64) -> serde_json::Value {
    if let Some(i) = as_exact_i64(value) {
        serde_json::json!(i)
    } else {
        serde_json::json!(value)
    }
}

#[derive(Clone)]
pub(super) enum BranchGuard<'a> {
    Expr { expr: &'a Expression<'a>, negated: bool },
    SwitchMatch { disc: &'a Expression<'a>, tests: Vec<&'a Expression<'a>> },
    SwitchNotMatch { disc: &'a Expression<'a>, test: &'a Expression<'a> },
}

pub(super) struct ReturnBranch<'a> {
    pub(super) guards: Vec<BranchGuard<'a>>,
    pub(super) extra_locals: Vec<&'a Statement<'a>>,
    pub(super) expr: &'a Expression<'a>,
}

/// The JSON value of a literal expression -- what a hook's initial value
/// can travel as. `None` for anything that needs evaluation: an identifier,
/// a call, a spread, a computed key.
fn literal_json<'e>(e: &Expression<'e>) -> Option<serde_json::Value> {
    let number = json_number;
    match e.get_inner_expression() {
        Expression::StringLiteral(s) => Some(serde_json::Value::String(s.value.to_string())),
        Expression::NumericLiteral(n) => Some(number(n.value)),
        Expression::BooleanLiteral(b) => Some(serde_json::Value::Bool(b.value)),
        Expression::NullLiteral(_) => Some(serde_json::Value::Null),
        Expression::TemplateLiteral(t) if t.expressions.is_empty() => t
            .quasis
            .first()
            .and_then(|q| q.value.cooked.as_ref())
            .map(|cooked| serde_json::Value::String(cooked.to_string())),
        Expression::UnaryExpression(unary) => {
            use oxc_syntax::operator::UnaryOperator;
            match (unary.operator, literal_json(&unary.argument)?) {
                (UnaryOperator::UnaryNegation, serde_json::Value::Number(n)) => {
                    n.as_f64().map(|f| number(-f))
                }
                (UnaryOperator::UnaryPlus, serde_json::Value::Number(n)) => {
                    Some(serde_json::Value::Number(n))
                }
                (UnaryOperator::LogicalNot, serde_json::Value::Bool(b)) => {
                    Some(serde_json::Value::Bool(!b))
                }
                _ => None,
            }
        }
        Expression::ArrayExpression(arr) => arr
            .elements
            .iter()
            .map(|el| match el {
                ArrayExpressionElement::Elision(_) => Some(serde_json::Value::Null),
                _ => el.as_expression().and_then(literal_json),
            })
            .collect::<Option<Vec<_>>>()
            .map(serde_json::Value::Array),
        Expression::ObjectExpression(obj) => {
            let mut map = serde_json::Map::new();
            for prop in &obj.properties {
                let ObjectPropertyKind::ObjectProperty(p) = prop else {
                    return None;
                };
                let key = match &p.key {
                    PropertyKey::StaticIdentifier(ident) => ident.name.to_string(),
                    PropertyKey::StringLiteral(s) => s.value.to_string(),
                    PropertyKey::NumericLiteral(n) => match number(n.value) {
                        serde_json::Value::Number(k) => k.to_string(),
                        _ => return None,
                    },
                    _ => return None,
                };
                map.insert(key, literal_json(&p.value)?);
            }
            Some(serde_json::Value::Object(map))
        }
        _ => None,
    }
}

impl<'a> Lowerer<'a> {
    /// A compiler for `source_text`, the contents of `file_path`, under
    /// `opts`. `resolver` answers the file's relative imports; nothing is
    /// read until an import asks for it. Every finding goes to `sink` as it
    /// is made.
    pub fn new(
        allocator: &'a Allocator,
        resolver: &'a dyn FileResolver,
        file_path: &Path,
        source_text: &'a str,
        opts: &CompileOptions<'_>,
        sink: &'a mut DiagnosticSink,
    ) -> Self {
        let mut initial = std::collections::BTreeMap::new();
        if let Some(obj) = opts.initial_state.and_then(serde_json::Value::as_object) {
            for (k, v) in obj {
                initial.insert(k.clone(), v.clone());
            }
        }
        Self {
            allocator,
            opts: Settings {
                trusted: opts.trust == Trust::Trusted,
                profile: opts.profile,
                scripting: opts.scripting,
                resolve_dir: opts.resolve_dir.map(Path::to_path_buf),
                component_libraries: opts.component_libraries.to_vec(),
                icons_config: crate::resolver::load_icons_config_from_resolve_dir(
                    opts.resolve_dir,
                    Some(resolver),
                ),
            },
            graph: ModuleGraph {
                resolver,
                import_root: import_root(opts.resolve_dir, file_path),
                route_source: source_text,
                modules: Vec::new(),
                by_path: HashMap::new(),
                tsconfig: None,
                libraries: Vec::new(),
            },
            walk: Walk {
                module: ModuleId::ROUTE,
                file_path: file_path.to_path_buf(),
                inline_stack: Vec::new(),
                inlined: Vec::new(),
                lowered_route_bodies: Vec::new(),
                handler_event: None,
                input_validity: None,
                control_value: None,
                form_has_native_action: false,
                element_drag_axis_mask: 0,
                enter_key_trigger: false,
                open_change_trigger: false,
                event_root: "$event",
                handler_cel_locals: Vec::new(),
                updater_return_target: None,
                inlining_helpers: Vec::new(),
                in_command_lowering: false,
                handler_tail: false,
                confirm_answers: Vec::new(),
                pending_try: None,
                in_loop_body: 0,
                loop_saw_break: false,
                loop_saw_continue: false,
                loop_comp_counter: 0,
                inlining_hooks: Vec::new(),
                inlined_custom_hooks: HashSet::new(),
                emit_depth: 0,
                inline_frame: 0,
                current_span: Span::default(),
                current_tag_kind: crate::span_table::TAG_KIND_ELEMENT,
                inside_form: false,
                component_props_element: false,
                node_ids: 0,
                snapshots: Vec::new(),
                instances: Vec::new(),
                instance_counts: HashMap::new(),
                in_repeater: 0,
                repeater_keys: Vec::new(),
                repeater_items: Vec::new(),
                guard_stack: Vec::new(),
                scope_frames: Vec::new(),
            },
            scope: Scope::default(),
            budget: Budgets::default(),
            audit: Audit::default(),
            state: StateSeeds { initial, ..StateSeeds::default() },
            helpers: Helpers::default(),
            components: Components::default(),
            styles: Styles::default(),
            i18n: RefCell::new(I18nCatalogState::default()),
            endpoints: endpoints::EndpointsState::default(),
            agents: agents::AgentState::default(),
            sink,
            screen: UIScreen::new(),
            emitted_custom_types: Vec::new(),
            outside_words: RefCell::new(HashSet::new()),
            prepass: aether_web_ssr::ScreenPrepassMeta::default(),
            span_table: crate::span_table::CompactSpanTable::with_capacity(256),
            keep_module_sources: false,
            phase_clock: None,
        }
    }

    /// Ends the current phase at `phase`, when timings were asked for.
    #[inline]
    fn mark_phase(&mut self, phase: Phase) {
        if let Some(clock) = &mut self.phase_clock {
            clock.mark(phase);
        }
    }

    /// 1-based line for `offset` in the current module's source.
    fn compute_line_number(&self, offset: u32) -> usize {
        self.module().line_index.line_of(offset as usize)
    }

    /// Span (line/column/snippet) for `offset..offset+length` in the current
    /// module's source.
    fn resolve_source_span(&self, offset: usize, length: usize) -> SourceSpan {
        self.module().line_index.resolve_span(offset, length)
    }

    #[inline(always)]
    fn format_current_node_id<'b>(&self, buf: &'b mut [u8; 8]) -> &'b str {
        let screen_id = self.screen.screen_id().as_bytes();
        aether_common::base62::node_id_seq(screen_id, self.walk.node_ids, buf)
    }

    /// The clause after "was omitted because" in AE2101/AE2102. Scripting is
    /// an app-wide setting: a route's trust decides where the clients run its
    /// script (sandboxed for an untrusted route), never whether it ships.
    const NO_SCRIPT_REASON: &'static str = "scripting is disabled for this app";

    /// Allocates the next auto id (`n_<6 base62 chars>`) and writes it onto `node`.
    ///
    /// This is the only writer of auto ids. `format_current_node_id` renders
    /// the id most recently allocated for callers that need it as a `&str`
    /// after the fact.
    #[inline(always)]
    fn assign_next_node_id(&mut self, node: &mut UINodeMut<'_>) {
        self.walk.node_ids += 1;
        let mut buf = [0u8; 8];
        node.set_id(self.format_current_node_id(&mut buf));
        self.span_table.record_node(
            self.walk.module.index() as u16,
            self.walk.inline_frame,
            self.walk.current_tag_kind,
            self.walk.current_span.start,
            self.walk.current_span.end,
        );
    }

    /// Lowers `expr` to CEL for a *binding* -- text, an attribute, a style, a
    /// render condition: a position with no other tier to fall back to.
    /// Cannot fail. Syntax the lowerer refuses is first offered to the
    /// `__ae_derive` bridge ([`Self::derive_state_expression`]): with
    /// scripting enabled and outside a handler, the script module computes
    /// the value into an `__ae_derived_*` state key, which the binding reads.
    /// Failing that, it is recorded in `audit.unsupported_expressions`
    /// (reported as AE1058 when the program is finished) and lowers to the
    /// `unknown` placeholder, which only a permissive compile ships; an
    /// exhausted budget is recorded in `budget.lower_overflow` the same way.
    /// Commands go through [`Self::try_to_proto_cel`] and take the script
    /// tier instead.
    fn to_proto_cel(&mut self, expr: &'a Expression<'a>) -> ProtoExpr {
        self.to_proto_cel_in(expr, self.scope.view)
    }

    /// [`Self::to_proto_cel`] for an expression written at `view`.
    fn to_proto_cel_in(&mut self, expr: &'a Expression<'a>, view: View) -> ProtoExpr {
        match self.try_to_proto_cel_in(expr, view) {
            Ok(lowered) => lowered,
            Err(LowerError::Budget) => unknown_expr(),
            Err(LowerError::Unsupported { what, span, fix }) => {
                // What CEL cannot express runs as JavaScript in the script
                // module, as the developer wrote it. A binding is refused
                // (AE1058) only where no script can stand in for it: no
                // script module (lean builds), a repeater row's locals, and
                // the constructs `can_derive_state_expression` disqualifies.
                if let Some(key) = self.derive_state_expression(None, expr, view, true) {
                    let mut e = ProtoExpr::new();
                    e.ident_expr_mut().set_name(&key);
                    return e;
                }
                self.refuse_binding(what, span, expr.span(), fix)
            }
        }
    }

    /// Records a binding the compiler will not lower -- `what` at `span`,
    /// inside the binding at `use_site` -- for [`Self::report_unsupported_expressions`]
    /// to turn into an AE1058 with `fix` as the suggested rewrite, and
    /// returns the placeholder that stands in for it.
    fn refuse_binding(
        &self,
        what: String,
        span: Span,
        use_site: Span,
        fix: Option<String>,
    ) -> ProtoExpr {
        self.audit.unsupported_expressions.borrow_mut().push(UnsupportedExpression {
            what,
            span,
            use_site,
            file: self.walk.file_path.clone(),
            fix,
        });
        unknown_expr()
    }

    /// Lowers `expr` to CEL against the scope frames in sight from the
    /// current view, the symbol table (module constants, state values,
    /// components: see the `Resolve` impl in `lower/symbols.rs`) and,
    /// inside a handler, its event parameter, or says why it cannot. Only a
    /// budget overflow is recorded here (it is a property of the whole
    /// compile); an unsupported expression is the caller's to report or to
    /// route to another tier.
    fn try_to_proto_cel(&self, expr: &Expression<'a>) -> Result<ProtoExpr, LowerError> {
        self.try_to_proto_cel_in(expr, self.scope.view)
    }

    /// [`Self::try_to_proto_cel`] for an expression written at `view`: a
    /// value substituted from a prop or constant, lowered where it was
    /// written.
    fn try_to_proto_cel_in(
        &self,
        expr: &Expression<'a>,
        view: View,
    ) -> Result<ProtoExpr, LowerError> {
        let ctx = LowerCtx::with_frames(&self.scope.frames, view, self, &self.budget.lower)
            .with_event(self.walk.handler_event.as_deref());
        let lowered = oxc_expr_to_proto_cel(expr, ctx);
        if let Ok(ref proto) = lowered {
            if self.opts.scripting {
                Self::observe_expr_words(&proto.as_view(), &mut self.outside_words.borrow_mut());
            }
            self.observe_lowered_proto_cel(expr, proto);
        }
        self.note_lowering_overflow(expr);
        self.note_component_date(expr, lowered.is_ok());
        self.note_scoped_locale_skipped(lowered.is_ok());
        lowered
    }

    /// [`Self::try_to_proto_cel`] for the body of a `useState` updater
    /// (`setX(c => c + step)`): `param`, when the updater names one, is the
    /// state value under `key`, innermost of everything but a callback's
    /// own locals; the props and constants in sight, the event and the
    /// symbol table read as for any binding.
    fn try_to_proto_cel_updater(
        &self,
        expr: &Expression<'a>,
        param: Option<&str>,
        key: &str,
    ) -> Result<ProtoExpr, LowerError> {
        let mut ctx =
            LowerCtx::with_frames(&self.scope.frames, self.scope.view, self, &self.budget.lower)
                .with_event(self.walk.handler_event.as_deref());
        if let Some(param) = param {
            ctx = ctx.with_updater(param, key);
        }
        let lowered = oxc_expr_to_proto_cel(expr, ctx);
        if let Ok(ref proto) = lowered {
            if self.opts.scripting {
                Self::observe_expr_words(&proto.as_view(), &mut self.outside_words.borrow_mut());
            }
            self.observe_lowered_proto_cel(expr, proto);
        }
        self.note_lowering_overflow(expr);
        self.note_component_date(expr, lowered.is_ok());
        self.note_scoped_locale_skipped(lowered.is_ok());
        lowered
    }

    /// Lowers a pure multi-statement callback body (`const`/`let`, `if`/`switch`,
    /// bounded loops, `return`) to CEL against the current scope frames.
    pub(super) fn try_lower_callback_block(
        &self,
        method_name: &str,
        stmts: &'a [Statement<'a>],
        span: Span,
    ) -> Result<ProtoExpr, LowerError> {
        let ctx =
            LowerCtx::with_frames(&self.scope.frames, self.scope.view, self, &self.budget.lower)
                .with_event(self.walk.handler_event.as_deref());
        let lowered =
            crate::expr::lower::lower_callback_block_in_ctx(method_name, stmts, ctx, span);
        if let Ok(ref proto) = lowered {
            if self.opts.scripting {
                Self::observe_expr_words(&proto.as_view(), &mut self.outside_words.borrow_mut());
            }
        }
        lowered
    }

    /// Runs `f` with `cond` pushed on [`Walk::guard_stack`]: what `f` lowers
    /// renders only while `cond` holds.
    pub(super) fn under_guard<R>(&mut self, cond: &ProtoExpr, f: impl FnOnce(&mut Self) -> R) -> R {
        self.walk.guard_stack.push(cond.clone());
        let out = f(self);
        self.walk.guard_stack.pop();
        out
    }

    /// Records the first expression whose lowering exhausted the budget.
    fn note_lowering_overflow(&self, expr: &Expression<'a>) {
        if self.budget.lower.overflow().is_some() && self.budget.lower_overflow.get().is_none() {
            self.budget.lower_overflow.set(Some(expr.span()));
        }
    }

    /// Records `warning[AE1079]` against `expr` when its lowering read a
    /// component-wise `new Date(y, m, ...)`. CEL builds that date in UTC
    /// on every client; JavaScript builds it in the device's time zone, so
    /// the two disagree by the zone's offset. Only a lowering that
    /// `succeeded` shipped the UTC reading -- one that failed goes to the
    /// script tier, which runs the JavaScript as written.
    fn note_component_date(&self, expr: &Expression<'a>, succeeded: bool) {
        if !self.budget.lower.take_component_date() || !succeeded {
            return;
        }
        let span = expr.span();
        let file = self.walk.file_path.to_string_lossy().to_string();
        let diag = AetherDiagnostic::warning_code(
            DiagnosticCode::ComponentDateReadAsUtc,
            "`new Date(year, month, ...)` is read in UTC here, not in the device's time zone.",
            file,
        )
        .with_explanation(
            "Multi-argument `new Date(y, m, ...)` lowers to UTC across all clients for cross-platform consistency, whereas JavaScript evaluates it in the local time zone.",
        )
        .with_suggested_fix(
            "Use `new Date(Date.UTC(year, month, ...))` for UTC, or pass a timestamp or ISO-8601 string with a timezone offset.",
        )
        .with_span(self.resolve_source_span(
            span.start as usize,
            span.end.saturating_sub(span.start) as usize,
        ));
        self.budget.component_dates.borrow_mut().push(diag);
    }

    /// Records `warning[AE2504]` for each formatter call whose options argument
    /// was computed at run time inside a `lang` scope during a successful CEL
    /// lowering.
    fn note_scoped_locale_skipped(&self, succeeded: bool) {
        let skipped = self.budget.lower.take_scoped_locale_skipped();
        if !succeeded {
            return;
        }
        for (fn_name, span) in skipped {
            self.push_scoped_locale_skipped(&fn_name, span);
        }
    }

    pub(super) fn push_scoped_locale_skipped(&self, fn_name: &str, span: Span) {
        self.push_i18n_diagnostic(
            DiagnosticSeverity::Warning,
            DiagnosticCode::ScopedFormatLocaleSkipped,
            format!(
                "`{fn_name}(...)` options are computed at run time, so the enclosing `lang` scope cannot be applied automatically."
            ),
            "Scoped formatting injects `locale` into literal options objects and preset strings at compile time. An options value built at run time may already carry its own `locale`, and CEL has no object-merge operator.",
            Some(
                "Pass an inline options literal (`{ ... }`), a preset string, or include `locale` in the options object.",
            ),
            span,
        );
    }

    /// Is `name` the event of the handler being lowered: its first
    /// parameter as a whole, or the runtime's own `$event`?
    fn is_handler_event(&self, name: &str) -> bool {
        name == "$event"
            || self.walk.handler_event.as_ref().is_some_and(|params| {
                params.iter().any(|(bound, path)| *bound == name && path == "$event")
            })
    }

    /// The CEL value of an SVG attribute. A quoted attribute is a string (it
    /// is one in JSX; `x="10"` is not retyped, D5), a `{...}` container is
    /// lowered like any other binding, with props and constants substituted
    /// and unsupported syntax reported.
    fn attr_value_to_proto_cel(
        &mut self,
        val: Option<&'a JSXAttributeValue<'a>>,
    ) -> Option<ProtoExpr> {
        match val {
            Some(JSXAttributeValue::StringLiteral(s)) => Some(cel_string(s.value.as_str())),
            Some(JSXAttributeValue::ExpressionContainer(c)) => match &c.expression {
                JSXExpression::StringLiteral(s) => Some(cel_string(s.value.as_str())),
                JSXExpression::NumericLiteral(n) => Some(cel_number(n.value)),
                JSXExpression::BooleanLiteral(b) => {
                    let mut expr = ProtoExpr::new();
                    expr.const_expr_mut().set_bool_value(b.value);
                    Some(expr)
                }
                JSXExpression::NullLiteral(_) => {
                    let mut expr = ProtoExpr::new();
                    expr.const_expr_mut().set_null_value(Default::default());
                    Some(expr)
                }
                _ => c.expression.as_expression().map(|e| self.to_proto_cel(e)),
            },
            _ => None,
        }
    }

    /// Derives the canonical route ID for `file_path` relative to
    /// [`CompileOptions::resolve_dir`] (falling back to the file stem for
    /// standalone / in-memory sources without a `resolve_dir`).
    pub(super) fn derive_route_id(&self, file_path: &Path) -> String {
        if let Some(ref root) = self.opts.resolve_dir {
            let stripped =
                file_path.strip_prefix(root).ok().map(std::borrow::Cow::Borrowed).or_else(|| {
                    let norm_file = normalize_lexically(file_path);
                    let norm_root = normalize_lexically(root);
                    norm_file
                        .strip_prefix(&norm_root)
                        .ok()
                        .map(|p| std::borrow::Cow::Owned(p.to_path_buf()))
                });
            if let Some(rel) = stripped {
                if let Some(rel_str) = rel.to_str() {
                    let clean = rel_str
                        .strip_suffix(".tsx")
                        .or_else(|| rel_str.strip_suffix(".jsx"))
                        .or_else(|| rel_str.strip_suffix(".ts"))
                        .or_else(|| rel_str.strip_suffix(".js"))
                        .unwrap_or(rel_str)
                        .trim_matches('/');
                    if !clean.is_empty() && clean != "in_memory" {
                        return format!("/{}", clean);
                    }
                }
            }
        }
        if let Some(stem) = file_path.file_stem().and_then(|s| s.to_str()) {
            if stem == "in_memory" {
                "/index".to_string()
            } else {
                format!("/{}", stem)
            }
        } else {
            "".to_string()
        }
    }

    /// Lowers `program` to the screen's wire bytes. `Err` means the compile
    /// stopped; the finding that stopped it is in the sink.
    pub fn compile_program(&mut self, program: &'a Program<'a>) -> Result<Vec<u8>, CompileError> {
        self.compile_program_screen(program).map(|c| c.bytes)
    }

    /// Lowers `program` to an in-memory [`crate::driver::CompiledScreen`].
    pub(crate) fn compile_program_screen(
        &mut self,
        program: &'a Program<'a>,
    ) -> Result<crate::driver::CompiledScreen, CompileError> {
        let derived_screen_id = self.derive_route_id(&self.walk.file_path);
        self.screen.set_screen_id(&derived_screen_id);

        // Collect every name this module binds, before any diagnostic runs.
        // AE1050 consults it to stay quiet about names the developer declared
        // themselves, so it has to be populated ahead of the statement pass
        // below, which is where expression diagnostics are emitted.
        {
            use oxc_ast_visit::Visit as _;
            let mut collector = DeclaredNameCollector::default();
            collector.visit_program(program);
            self.audit.declared_names = collector.names;
        }

        // The route is the first module of the graph. Registering it resolves
        // every identifier reference to the binding it actually names and
        // records which scope declared that binding. `audit.declared_names`
        // above can only say "this module binds this name somewhere", which
        // cannot separate a module constant from a component-body local -- and
        // that distinction decides whether an expression can reach the value at
        // all. Populating the reference ids also annotates the AST in place,
        // so later passes read them straight off the nodes.
        let route =
            self.register_module(self.walk.file_path.clone(), self.graph.route_source, program);
        debug_assert_eq!(route, ModuleId::ROUTE);
        self.mark_phase(Phase::Semantic);

        let mut target_func: Option<&'a Function<'a>> = None;
        let mut target_ident: Option<&'a str> = None;
        let mut fallback_func: Option<&'a Function<'a>> = None;
        let mut declared_functions: HashMap<&'a str, &'a Function<'a>> = HashMap::new();
        let mut candidate_functions: Vec<(
            &'a Function<'a>,
            &'a Statement<'a>,
            Option<String>,
            Option<(u32, u32)>,
        )> = Vec::new();

        let mut helper_statements: Vec<&'a Statement<'a>> = Vec::new();
        let mut export_function_names: Vec<String> = Vec::new();
        let mut export_function_spans: HashMap<String, (u32, u32)> = HashMap::new();
        // Module-level bindings whose initializer is not a function.
        //
        // Kept apart from `export_function_names` because that list drives
        // AE2102 ("Omitted Helper Function"), which is an error and
        // would be plainly wrong about a constant. These names still need
        // publishing so JSX expressions can reach them.
        let mut module_value_names: Vec<String> = Vec::new();

        // Which functions are components is decided per declaration below,
        // partly by whether a tag names them anywhere in the file (1.14;
        // `Module::tags`).

        // The route's own exports, finalized before its imports are walked so
        // that a module importing back from the route in a cycle binds them;
        // finalized again, with its imports and re-exports, after the pass.
        self.finalize_module_exports(ModuleId::ROUTE);
        self.load_component_libraries()?;

        // 2. Single unified statement pass: imports, exports, metadata, stylesheets, target
        //    resolution, and AST diagnostics
        for stmt in &program.body {
            // A local stand-in for an ambient hook (`const useWindowDimensions = () => {..}`,
            // often with `window` resize listeners) is dead code: calls resolve to the ambient
            // hook by name (`hooks::parse_hook`), so it is neither validated nor emitted.
            if declares_ambient_hook_stand_in(stmt) || self.try_register_custom_media_hook(stmt) {
                continue;
            }
            match stmt {
                Statement::ImportDeclaration(import_decl) => {
                    self.process_import_declaration(import_decl, ModuleId::ROUTE)?;
                }
                // Re-exports load their sources as `process_module_imports`
                // does for every other module; the route's tables are
                // refreshed after each, so a module imported later in a
                // cycle sees what the route re-exports above it.
                Statement::ExportFromDeclaration(export_from)
                    if !crate::resolver::is_type_only_reexport(export_from) =>
                {
                    self.validate_statement_diagnostics(stmt);
                    self.load_reexport_module(
                        export_from.span,
                        export_from.source.value.as_str(),
                        ModuleId::ROUTE,
                        modules::ReexportNames::Named(&export_from.specifiers),
                    )?;
                    self.finalize_module_exports(ModuleId::ROUTE);
                }
                Statement::ExportAllDeclaration(export_all)
                    if !export_all.export_kind.is_type() =>
                {
                    self.validate_statement_diagnostics(stmt);
                    self.load_reexport_module(
                        export_all.span,
                        export_all.source.value.as_str(),
                        ModuleId::ROUTE,
                        if export_all.exported.is_some() {
                            modules::ReexportNames::StarAs
                        } else {
                            modules::ReexportNames::Star
                        },
                    )?;
                    self.finalize_module_exports(ModuleId::ROUTE);
                }
                Statement::ExportDefaultDeclaration(exp) => {
                    self.validate_statement_diagnostics(stmt);
                    match &exp.declaration {
                        ExportDefaultDeclarationKind::FunctionDeclaration(func) => {
                            target_func = Some(func.as_ref());
                            self.classify(
                                declared_symbol(func),
                                Binding::Component { func: func.as_ref(), module: ModuleId::ROUTE },
                            );
                        }
                        ExportDefaultDeclarationKind::Identifier(ident) => {
                            target_ident = Some(ident.name.as_str());
                        }
                        _ => {
                            if let Some(func) = self.module().functions.default {
                                target_func = Some(func);
                            }
                        }
                    }
                }
                Statement::ExportDeclaration(exp) => {
                    self.validate_statement_diagnostics(stmt);
                    let mut is_metadata_or_revalidate = false;
                    if let Declaration::VariableDeclaration(var_decl) = &exp.declaration {
                        self.extract_stylesheet_declarations(&var_decl);
                        for decl in &var_decl.declarations {
                            if let BindingPattern::BindingIdentifier(id) = &decl.id {
                                if id.name == "metadata" {
                                    is_metadata_or_revalidate = true;
                                    if let Some(init) = &decl.init {
                                        self.extract_metadata_export(init);
                                    }
                                } else if id.name == "mcpApp" {
                                    is_metadata_or_revalidate = true;
                                    if let Some(init) = &decl.init {
                                        self.extract_mcp_app_export(init);
                                    }
                                } else if id.name == "revalidate" {
                                    is_metadata_or_revalidate = true;
                                    if let Some(seconds) = decl
                                        .init
                                        .as_ref()
                                        .and_then(|e| hooks::revalidate_seconds_literal(e))
                                    {
                                        self.screen.set_revalidate_seconds(seconds);
                                    }
                                }
                            }
                        }
                    }
                    if !is_metadata_or_revalidate {
                        match &exp.declaration {
                            Declaration::FunctionDeclaration(func) => {
                                if self.is_component_declaration(func) {
                                    // A component (1.14): inlined at its tag,
                                    // never in the module.
                                    if let Some(ref id) = func.id {
                                        declared_functions.insert(id.name.as_str(), func.as_ref());
                                        self.components.names.insert(id.name.to_string());
                                        self.classify(
                                            id.symbol_id.get(),
                                            Binding::Component {
                                                func: func.as_ref(),
                                                module: ModuleId::ROUTE,
                                            },
                                        );
                                    }
                                } else {
                                    if let Some(ref id) = func.id {
                                        let name = id.name.to_string();
                                        export_function_spans
                                            .insert(name.clone(), (id.span.start, id.span.end));
                                        export_function_names.push(name);
                                        declared_functions.insert(id.name.as_str(), func.as_ref());
                                        self.classify(id.symbol_id.get(), Binding::Helper);
                                    }
                                    helper_statements.push(stmt);
                                }
                            }
                            Declaration::VariableDeclaration(var_decl) => {
                                for decl in &var_decl.declarations {
                                    if let BindingPattern::BindingIdentifier(id) = &decl.id {
                                        let name_str = id.name.as_str();
                                        if let Some(&func) =
                                            self.module().functions.declared.get(name_str)
                                        {
                                            declared_functions.insert(name_str, func);
                                            if fallback_func.is_none()
                                                && (name_str == "App"
                                                    || name_str == "Layout"
                                                    || name_str.ends_with("Screen")
                                                    || name_str.ends_with("Hub"))
                                            {
                                                fallback_func = Some(func);
                                            }
                                        }
                                    }
                                }
                                if self.classify_module_variables(
                                    var_decl,
                                    &mut export_function_spans,
                                    &mut export_function_names,
                                    &mut module_value_names,
                                ) {
                                    helper_statements.push(stmt);
                                }
                            }
                            Declaration::ClassDeclaration(class) if !class.declare => {
                                if let Some(id) = &class.id {
                                    self.classify(
                                        id.symbol_id.get(),
                                        Binding::ModuleValue { init: None },
                                    );
                                    module_value_names.push(id.name.to_string());
                                }
                                helper_statements.push(stmt);
                            }
                            _ => {
                                helper_statements.push(stmt);
                            }
                        }
                    }
                }
                Statement::FunctionDeclaration(func) => {
                    self.validate_statement_diagnostics(stmt);
                    let mut fn_name: Option<String> = None;
                    let mut fn_span: Option<(u32, u32)> = None;
                    if let Some(ref id) = func.id {
                        let name_str = id.name.as_str();
                        declared_functions.insert(name_str, func.as_ref());
                        if fallback_func.is_none()
                            && (name_str == "App"
                                || name_str == "Layout"
                                || name_str.ends_with("Screen")
                                || name_str.ends_with("Hub"))
                        {
                            fallback_func = Some(func.as_ref());
                        }
                        fn_name = Some(id.name.to_string());
                        fn_span = Some((id.span.start, id.span.end));
                    }
                    candidate_functions.push((func.as_ref(), stmt, fn_name, fn_span));
                }
                Statement::VariableDeclaration(var_decl) => {
                    self.validate_statement_diagnostics(stmt);
                    self.extract_stylesheet_declarations(var_decl);
                    for decl in &var_decl.declarations {
                        if let BindingPattern::BindingIdentifier(id) = &decl.id {
                            let name_str = id.name.as_str();
                            if let Some(&func) = self.module().functions.declared.get(name_str) {
                                declared_functions.insert(name_str, func);
                                if fallback_func.is_none()
                                    && (name_str == "App"
                                        || name_str == "Layout"
                                        || name_str.ends_with("Screen")
                                        || name_str.ends_with("Hub"))
                                {
                                    fallback_func = Some(func);
                                }
                            }
                        }
                    }
                    if self.classify_module_variables(
                        var_decl,
                        &mut export_function_spans,
                        &mut export_function_names,
                        &mut module_value_names,
                    ) {
                        helper_statements.push(stmt);
                    }
                }
                Statement::ClassDeclaration(class) if !class.declare => {
                    self.validate_statement_diagnostics(stmt);
                    if let Some(id) = &class.id {
                        self.classify(id.symbol_id.get(), Binding::ModuleValue { init: None });
                        module_value_names.push(id.name.to_string());
                    }
                    helper_statements.push(stmt);
                }
                _ => {
                    self.validate_statement_diagnostics(stmt);
                }
            }
        }
        self.finalize_module_exports(ModuleId::ROUTE);
        self.mark_phase(Phase::Modules);

        // Resolve target function from direct export, identifier lookup, or fallback
        if target_func.is_none() {
            if let Some(ident_name) = target_ident {
                target_func = declared_functions.get(ident_name).copied();
            }
        }
        if target_func.is_none() {
            target_func = fallback_func;
        }

        // Every other top-level function is a component or a helper (1.14):
        // a component is inlined at its tag and never enters the module; a
        // helper is hoisted into it and published.
        for (func_ref, stmt, fn_name, fn_span) in candidate_functions {
            let is_target = target_func.map_or(false, |t| std::ptr::eq(func_ref, t));
            if is_target {
                self.classify(
                    declared_symbol(func_ref),
                    Binding::Component { func: func_ref, module: ModuleId::ROUTE },
                );
                continue;
            }
            if self.is_component_declaration(func_ref) {
                self.classify(
                    declared_symbol(func_ref),
                    Binding::Component { func: func_ref, module: ModuleId::ROUTE },
                );
                if let Some(name) = fn_name {
                    self.components.names.insert(name);
                }
                continue;
            }
            self.classify(declared_symbol(func_ref), Binding::Helper);
            if let (Some(name), Some(span)) = (fn_name, fn_span) {
                export_function_spans.insert(name.clone(), span);
                export_function_names.push(name);
            }
            helper_statements.push(stmt);
        }

        self.strip_compile_time_constants(&mut helper_statements, &mut module_value_names);

        // Module values join the helper functions here so the identifier
        // resolver reaches them through `Aether.helpers` rather than emitting a
        // bare name that would be unbound wherever the expression runs. The
        // route's top level claims its names in the script module's block
        // before anything else is hoisted, so it keeps them.
        let root_scope = self.module().scoping.root_scope_id();
        for name in export_function_names.iter().chain(module_value_names.iter()) {
            match self.module().scoping.find_binding(root_scope, name.as_str().into()) {
                Some(symbol) => {
                    self.claim_helper_name((ModuleId::ROUTE, symbol), name);
                }
                None => {
                    self.helpers.known.insert(name.clone());
                }
            }
        }
        // What the route reads of its imported modules goes into the script
        // module with it: everything its hoisted statements read, and every
        // helper its components call.
        for stmt in &helper_statements {
            self.demand_reads(ModuleId::ROUTE, true, |reads| {
                oxc_ast_visit::Visit::visit_statement(reads, stmt)
            });
        }
        self.demand_reads(ModuleId::ROUTE, false, |reads| {
            oxc_ast_visit::Visit::visit_program(reads, program)
        });

        let func = match target_func {
            Some(f) => f,
            None => {
                let file_path_str = self.walk.file_path.to_string_lossy();
                let msg = format!(
                    "File '{}' does not contain a default exported component returning JSX.",
                    file_path_str
                );
                self.sink.push(
                    AetherDiagnostic::fatal_code(
                        DiagnosticCode::MissingDefaultScreenExport,
                        &msg,
                        &*file_path_str,
                    )
                    .with_suggested_fix("Export a default function returning a JSX root element."),
                );
                return Err(CompileError::Aborted);
            }
        };

        self.components.root = Some(func);
        let mut root_node = self.compile_screen_root(func)?;
        self.resolve_screen_channel_placeholders();
        self.finish_agent_tools(root_node.as_view());

        // Only now is it possible to tell a broken expression from a rewritten
        // one. `compile_function_body` is what classifies the state, ref and
        // prop bindings in the symbol table, so an audit run any earlier
        // would report every `useState` binding in the file.
        self.audit_jsx_expression_identifiers(program);
        self.audit_inlined_components();
        self.mark_phase(Phase::Lower);

        if !self.walk.inlined_custom_hooks.is_empty() {
            helper_statements.retain(|stmt| {
                !self.walk.inlined_custom_hooks.contains(&(ModuleId::ROUTE, stmt.span()))
            });
            self.helpers
                .module_statements
                .retain(|(m, stmt)| !self.walk.inlined_custom_hooks.contains(&(*m, stmt.span())));
            self.helpers
                .statements
                .retain(|(m, stmt)| !self.walk.inlined_custom_hooks.contains(&(*m, stmt.span())));
        }

        self.write_lifecycle_scopes();
        self.prune_and_commit_derived_bindings(root_node.as_view());
        self.check_collapsing_headers(root_node.as_view());
        self.check_scroll_linked_bindings(root_node.as_view());
        if self.opts.scripting {
            let inlined = self.audit.inlined_helpers.borrow();
            let has_uninlined_helpers = export_function_names
                .iter()
                .chain(self.helpers.names.iter())
                .any(|name| !inlined.contains(name));
            drop(inlined);
            if self.helpers.script_used
                || has_uninlined_helpers
                || !self.helpers.mount_statements.is_empty()
                || !self.helpers.state_init_statements.is_empty()
                || !self.helpers.derivation_statements.is_empty()
                || !self.helpers.namespace_names.is_empty()
            {
                // Everything the module binds at top level that an expression
                // might name. Helper functions, component-local helpers and
                // plain constants alike: all three survive into the script
                // module's IIFE, so all three can be published.
                let mut promoted_names = export_function_names.clone();
                for name in self
                    .helpers
                    .names
                    .iter()
                    .chain(module_value_names.iter())
                    .chain(self.helpers.module_values.iter())
                {
                    if !promoted_names.contains(name) {
                        promoted_names.push(name.clone());
                    }
                }
                // Of those, the module publishes only what something outside
                // it can reach: a name the rest of the screen carries -- a
                // handler payload's `Aether.helpers.name`, a binding's call
                // or identifier, a dialog button's action, a hook's name --
                // as an identifier word of its `Debug` rendering (every
                // string and name the screen holds, in quotes). A name that
                // appears nowhere but the module (`buildData`, a word list
                // only it indexes) stays a local of the module. A word that
                // merely looks like a name keeps it published, and so does a
                // name whose spelling the rendering escapes (non-ASCII). The
                // route file's own top-level functions stay published whatever
                // the screen names (a route `loader` / `action`, a function a
                // tool calls by name); its constants and the component bodies'
                // helpers follow the rule.
                self.observe_screen_top_level_words();
                let outside_words = std::mem::take(self.outside_words.get_mut());
                self.project_stripped(&mut helper_statements, &outside_words, &mut promoted_names);
                promoted_names.retain(|name| {
                    !name.is_ascii()
                        || outside_words.contains(name)
                        || export_function_names.contains(name)
                });

                // The imported modules' declarations first, as the imports
                // they are would evaluate before the route; then the route's;
                // then the component bodies' helpers.
                let statements: Vec<ModuleStatement<'a>> = self
                    .ordered_module_statements()
                    .into_iter()
                    .chain(helper_statements.iter().map(|stmt| (ModuleId::ROUTE, *stmt)))
                    .chain(self.helpers.statements.iter().copied())
                    .collect();
                let helper_js = self.module_script(&statements, &promoted_names, &outside_words);
                self.prepass.observe_script_module(&helper_js);
                self.screen.set_script_module(&helper_js);
            } else if self.helpers.web_scripts {
                actions::clear_trusted_web_scripts(&mut root_node.as_mut());
            }
        } else {
            // No script module: every helper the route declared is reported,
            // because nothing will be able to call it.
            let mut all_helper_names = export_function_names.clone();
            for name in &self.helpers.names {
                if !all_helper_names.contains(name) {
                    all_helper_names.push(name.clone());
                }
            }
            // A helper a binding inlined into CEL is not reported: the
            // binding no longer calls it. Inlined helpers are recorded under
            // the name their declaration claimed (`Resolve::note_helper_inlined`),
            // so a renamed helper (`fmt$1`) is matched only by its own claim.
            let inlined = self.audit.inlined_helpers.borrow().clone();
            all_helper_names.retain(|name| !inlined.contains(name));
            for helper_name in all_helper_names {
                let span_opt = self
                    .helpers
                    .spans
                    .get(&helper_name)
                    .or_else(|| export_function_spans.get(&helper_name))
                    .copied();
                let declared_as = self
                    .helpers
                    .declared_as
                    .get(&helper_name)
                    .cloned()
                    .unwrap_or_else(|| helper_name.clone());

                let mut diag = self.no_script_diagnostic(
                    DiagnosticCode::LeanModeOmittedHelper,
                    format!(
                        "Helper function '{}' was omitted from the bundle because {}.",
                        declared_as,
                        Self::NO_SCRIPT_REASON
                    ),
                );

                if let Some((start, end)) = span_opt {
                    let len = (end.saturating_sub(start)) as usize;
                    diag = diag.with_span(self.resolve_source_span(start as usize, len));
                }

                self.sink.push(diag);
            }
        }
        self.mark_phase(Phase::Script);
        self.emit_screen_derived_bindings();

        let mut initial_state_map = serde_json::Map::with_capacity(self.state.initial.len());
        for (k, v) in std::mem::take(&mut self.state.initial) {
            self.screen.initial_state_mut().insert(k.as_str(), json_to_literal_value(&v));
            initial_state_map.insert(k, v);
        }
        let initial_state = serde_json::Value::Object(initial_state_map);
        for ct in std::mem::take(&mut self.emitted_custom_types) {
            self.screen.component_dependencies_mut().insert(ct.as_str(), "custom");
        }
        if self.screen.app_version().to_str().unwrap_or("").is_empty() {
            self.screen.set_app_version("1.0.0");
        }
        self.screen.set_root(root_node);

        // Every `useMedia` on the screen, in key order. Each entry travels with
        // both readings: the text, which the web hands to `matchMedia`, and the
        // lowered comparison, which Android and iOS evaluate whenever the
        // environment changes. Bindings reference only the key, so neither
        // platform has to know which mechanism the other used.
        for (key, (query, compiled)) in std::mem::take(&mut self.state.media_queries) {
            let mut mq = layout_rust_proto::MediaQuery::new();
            mq.set_key(key.as_str());
            mq.set_query(query.as_str());
            mq.set_fallback(compiled.fallback_cel());
            self.screen.media_queries_mut().push(mq);
        }

        for (state_key, (entity_type, entity_id_expr)) in
            std::mem::take(&mut self.state.entity_bindings)
        {
            let mut eb = layout_rust_proto::EntityBinding::new();
            eb.set_state_key(&state_key);
            eb.set_entity_type(&entity_type);
            eb.set_entity_id_expr(entity_id_expr);
            self.screen.entity_bindings_mut().push(eb);
        }

        if !self.styles.inline_css.is_empty() {
            let combined_css = self.styles.inline_css.join("\n");
            self.screen.set_css_passthrough(&combined_css);
            if self.screen.has_root() {
                let (style_layer, ..) = aether_web_ssr::css::parse_css_to_layer_with_profile(
                    aether_web_ssr::Layer::App,
                    "app",
                    &combined_css,
                    CompilerProfile::Permissive,
                );
                let mut rule_index = aether_styles::RuleIndex::new();
                let _ = rule_index.add_layer(style_layer.as_view(), "<inline>");
                let mut table_builder = aether_styles::TableBuilder::new();
                let _ = aether_styles::link_tree(
                    self.screen.root_mut(),
                    &rule_index,
                    &aether_styles::LinkOptions::CSS,
                    &mut table_builder,
                );
                aether_styles::register_media_queries(&mut self.screen, &rule_index);
                let route_table = table_builder.finish();
                let hash = route_table.styles_hash().to_str().unwrap_or_default().to_string();
                self.screen.set_route_styles(route_table);
                self.screen.set_style_table_hash(&hash);
            }
        }

        self.finalize_i18n_framework_keys();
        let (i18n_messages, i18n_diagnostics) = {
            let mut i18n_state = self.i18n.borrow_mut();
            (std::mem::take(&mut i18n_state.messages), std::mem::take(&mut i18n_state.diagnostics))
        };
        if !i18n_messages.is_empty() {
            aether_literal_json::set_screen_messages(&mut self.screen, &i18n_messages);
        }
        for diag in i18n_diagnostics {
            self.push_diagnostic_once(diag);
        }

        self.report_unsupported_expressions();
        self.report_script_fallbacks();
        self.report_script_overflow()?;
        for diag in self.budget.component_dates.take() {
            self.push_diagnostic_once(diag);
        }

        if let (Some(overflow), Some(span)) =
            (self.budget.lower.overflow(), self.budget.lower_overflow.take())
        {
            let (message, explanation) = match overflow {
                LowerOverflow::Depth => (
                    format!("Expressions are nested more than {MAX_LOWER_DEPTH} levels deep here once props and constants are substituted."),
                    "Prop and constant substitution exceeded the maximum recursion depth (usually caused by a circular reference). Break the cycle or move the computation into a helper function.",
                ),
                LowerOverflow::Size => (
                    format!("The screen's expressions expand to more than {MAX_LOWER_NODES} nodes once props and constants are substituted; this expression crossed the limit."),
                    "Inlining props and constants expanded this screen's bindings past the node limit. Store shared values in `useState` or compute them in a helper function instead of chaining large constant expressions.",
                ),
            };
            return Err(self.fatal_at(
                DiagnosticCode::NestingLimitExceeded,
                message,
                span,
                explanation,
            ));
        }

        // Every nested message in the screen -- the screen itself, nodes, their
        // styles, bindings and expressions -- counts against the wire format's
        // nesting limit of 100, which the encoders enforce the same way the
        // decoders do. `limits` bounds the element tree alone; what hangs off
        // the deepest node decides whether the whole still fits, so until the
        // compiler counts the emitted messages exactly the encoder has the
        // last word, and its refusal is reported as the nesting error it is.
        // Which encoder refuses depends on the protobuf kernel: upb's own
        // `serialize`, or the canonical re-encode after the C++ kernel
        // serialized without a depth limit. `is_nesting_limit` covers both.
        //
        // The bytes are the canonical encoding (`aether_wire`): map entries in
        // key order, with every marked component subtree's content LFH assigned,
        // so equal screens serialize to equal bytes in every process.
        self.mark_phase(Phase::Finish);
        aether_lfh::assign_subtree_lfhs(&mut self.screen);
        self.span_table.set_screen_id(self.screen.screen_id().as_bytes());
        let serialized = self.screen.serialize_canonical();
        self.mark_phase(Phase::Serialize);
        let pb_bytes = match serialized {
            Ok(bytes) => bytes,
            Err(e) if e.is_nesting_limit() => {
                self.sink.push(self.build_nesting_limit_diagnostic());
                return Err(CompileError::Aborted);
            }
            Err(e) => {
                // The runtime's own bytes did not round-trip through upb: a
                // schema or shim bug, never something the author wrote.
                let message = format!(
                    "The compiled screen could not be put into canonical wire form: {e}. This is a compiler bug; please report it together with the source file."
                );
                let file = self.walk.file_path.to_string_lossy().to_string();
                self.sink.push(AetherDiagnostic::fatal_code(
                    DiagnosticCode::CompilationFailure,
                    message,
                    file,
                ));
                return Err(CompileError::Aborted);
            }
        };
        if self.keep_module_sources {
            self.span_table.modules = self
                .graph
                .modules
                .iter()
                .map(|m| crate::span_table::ModuleSourceEntry {
                    file_path: m.path.to_string_lossy().into_owned(),
                    source: m.source.to_owned(),
                })
                .collect();
        }
        Ok(crate::driver::CompiledScreen {
            screen: std::mem::take(&mut self.screen),
            bytes: pb_bytes,
            initial_state,
            prepass: std::mem::take(&mut self.prepass),
            span_table: std::mem::take(&mut self.span_table),
        })
    }

    /// Runs the statement pass over a component body (hooks, helpers, local
    /// constants) and lowers its return expression under `parent`. The body
    /// is on `bodies` and at the head of the view throughout, so a name met
    /// while it is lowered resolves in its scope first (`binding_named`).
    /// `params` is the frame binding the body's parameters -- the call's
    /// props -- for an inlined component.
    fn compile_function_body(
        &mut self,
        func: &'a Function<'a>,
        params: Option<FrameId>,
        parent: &mut Parent<'_, '_>,
    ) -> Result<(), CompileError> {
        if self.walk.module == ModuleId::ROUTE
            && !self.walk.lowered_route_bodies.contains(&func.span)
        {
            self.walk.lowered_route_bodies.push(func.span);
        }
        let Some(scope) = func.scope_id.get() else {
            return self.lower_function_body(func, parent);
        };
        let saved_view = self.scope.view;
        let bodies_mark = self.scope.bodies.len();
        let frames_mark = self.scope.frames.len();
        let lexical_parent = self.lexical_enclosing_body(self.walk.module, scope, bodies_mark);
        let id = BodyId::new(bodies_mark);
        self.scope.bodies.push(Body {
            module: self.walk.module,
            scope,
            parent: self.scope.view,
            params,
            lexical_parent,
            active_frame: None,
        });
        if let Some(params) = params {
            self.scope.frames[params.index()].set_body(id);
        }
        self.scope.view.body = Some(id);
        self.enter_scope_frame();
        let result = self.lower_function_body(func, parent);
        self.exit_scope_frame();
        self.scope.view = saved_view;
        if !self.walk.inline_stack.is_empty() {
            // The next sibling body is pushed under the same id; truncate any
            // custom-hook bodies and frames opened inside this inlined component.
            self.scope.bodies.truncate(bodies_mark);
            self.scope.frames.truncate(frames_mark);
            self.scope.instance_state.retain(|&(body, _), _| body.index() < bodies_mark);
            // A truncated custom-hook body's id is reused by the next sibling
            // body, which must not inherit the custom-hook allowances.
            self.scope.custom_hook_bodies.retain(|body| body.index() < bodies_mark);
        }
        result
    }

    /// The body of [`Self::compile_function_body`].
    fn lower_function_body(
        &mut self,
        func: &'a Function<'a>,
        parent: &mut Parent<'_, '_>,
    ) -> Result<(), CompileError> {
        let Some(body) = func.body.as_ref() else {
            return Err(self.fatal_at(
                DiagnosticCode::ComponentReturnsNoJsx,
                "This component function has no body, so there is nothing to render.".to_owned(),
                func.span,
                "A component is a function whose body returns JSX. A declaration without a body (an overload signature or a `declare`d function) has nothing the compiler can lower.",
            ));
        };

        let mut branches: Vec<ReturnBranch<'a>> = Vec::new();
        let mut running_guards: Vec<BranchGuard<'a>> = Vec::new();
        let mut exhausted = false;
        let mut local_scope: HashMap<&'a str, FrameBinding<'a>> = HashMap::new();
        let mut let_symbols: HashMap<&'a str, Option<SymbolId>> = HashMap::new();
        // The body's mount effects, lowered once its JSX is (`lower/mount.rs`).
        let mut mount_effects: Vec<MountEffect<'a>> = Vec::new();

        for stmt in &body.statements {
            if !exhausted {
                // `const xs = []; if (c) xs.push(x);` folds like a `let`.
                body_loops::adopt_pushed_arrays(stmt, &local_scope, &mut let_symbols);
            }
            match stmt {
                Statement::VariableDeclaration(var_decl) => {
                    self.extract_stylesheet_declarations(var_decl);
                    let mut is_hook_decl = false;
                    for decl in &var_decl.declarations {
                        if let Some(init) = &decl.init {
                            if !running_guards.is_empty() {
                                if let Some(hook) = hook_call_name(init) {
                                    self.report_hook_after_guard(hook, init.span());
                                }
                            }
                            let pushed_locals = if !local_scope.is_empty() {
                                self.push_body_frame(local_scope.clone());
                                true
                            } else {
                                false
                            };
                            let built_in_hook = self.inspect_hook_or_var(&decl.id, init);
                            if pushed_locals {
                                self.pop_frame();
                            }
                            if built_in_hook
                                || self.try_inline_custom_hook(
                                    Some(&decl.id),
                                    init,
                                    &mut local_scope,
                                    &mut mount_effects,
                                )
                            {
                                is_hook_decl = true;
                            }
                        }
                    }
                    if !is_hook_decl {
                        let nested_component = self.nested_component_in(var_decl);
                        let is_let_decl = matches!(
                            var_decl.kind,
                            VariableDeclarationKind::Let | VariableDeclarationKind::Var
                        );
                        for decl in &var_decl.declarations {
                            if is_let_decl {
                                self.bind_local_let_declarator(
                                    decl,
                                    stmt,
                                    nested_component.as_deref(),
                                    &mut local_scope,
                                    &mut let_symbols,
                                );
                                continue;
                            }
                            let Some(init) = &decl.init else {
                                continue;
                            };
                            let is_local_comp_init = matches!(
                                &decl.id,
                                BindingPattern::BindingIdentifier(id)
                                    if self.is_local_component_declarator(id.name.as_str(), init)
                            );
                            let subst_init = if is_local_comp_init {
                                init
                            } else {
                                self.substitute_let_locals_in_expr(init, &local_scope, &let_symbols)
                            };
                            self.bind_local_const_declarator(
                                &decl.id,
                                subst_init,
                                stmt,
                                nested_component.as_deref(),
                                &mut local_scope,
                            );
                        }
                    }
                }
                Statement::FunctionDeclaration(func_decl) => {
                    self.note_component_local_declaration(func_decl.as_ref(), stmt);
                }
                Statement::ExpressionStatement(expr_stmt) => {
                    if let Expression::CallExpression(call) =
                        expr_stmt.expression.without_parentheses()
                    {
                        let callee_name = match &call.callee {
                            Expression::Identifier(ident) => Some(ident.name.as_str()),
                            _ => None,
                        };
                        if !running_guards.is_empty() {
                            if let Some(hook) = hook_call_name(&expr_stmt.expression) {
                                self.report_hook_after_guard(hook, call.span);
                            }
                        }
                        if let Some("useQuery" | "useEntity" | "useEntitySet") = callee_name {
                            self.extract_query_hook(call);
                        } else if callee_name == Some("useTool") {
                            self.record_agent_tool(call);
                        } else if self.try_inline_custom_hook(
                            None,
                            &expr_stmt.expression,
                            &mut local_scope,
                            &mut mount_effects,
                        ) {
                            // Inlined custom hook called as a statement.
                        } else {
                            // A hook called as a statement is lowered or
                            // refused; never hoisted into the module, which
                            // runs once, when the page's scripts load.
                            match self.hook_statement(call) {
                                HookStatement::Mount(effect) => mount_effects.push(effect),
                                HookStatement::Refused { callee, why } => {
                                    self.report_hook_survives(&callee, call.span, why);
                                }
                                HookStatement::Plain => {
                                    if !exhausted
                                        && self.try_apply_let_assignment_expr(
                                            &expr_stmt.expression,
                                            &mut local_scope,
                                            &let_symbols,
                                        )
                                    {
                                        // Mutated a component-body `let` or `const` array binding
                                        // before `return`.
                                    } else {
                                        self.helpers.script_used = true;
                                        self.hoist_statement(stmt);
                                    }
                                }
                            }
                        }
                    } else if !exhausted
                        && self.try_apply_let_assignment_expr(
                            &expr_stmt.expression,
                            &mut local_scope,
                            &let_symbols,
                        )
                    {
                        // Mutated a component-body `let` binding before `return`.
                    } else {
                        self.helpers.script_used = true;
                        self.hoist_statement(stmt);
                    }
                }
                Statement::ReturnStatement(ret) => {
                    // The first unconditional `return` ends the body, as it
                    // does when the function runs; a later one is unreachable.
                    // Declarations after it still hoist, so the walk goes on.
                    if !exhausted {
                        if let Some(arg) = ret.argument.as_ref() {
                            branches.push(ReturnBranch {
                                guards: running_guards.clone(),
                                extra_locals: Vec::new(),
                                expr: arg,
                            });
                        }
                        exhausted = true;
                    }
                }
                Statement::IfStatement(_) | Statement::SwitchStatement(_) => {
                    if !exhausted {
                        if !self.collect_branch_stmt(
                            stmt,
                            &mut running_guards,
                            &mut branches,
                            &mut exhausted,
                        ) && !self.try_apply_let_branch_stmt(
                            stmt,
                            &mut local_scope,
                            &let_symbols,
                        ) {
                            self.report_unsupported_component_statement(func, stmt);
                        }
                    }
                }
                // Imperative loops, try/catch, and bare blocks at the top level
                // of a component body are not modeled and emit AE1071.
                // Type-level declarations and `;` contribute nothing and stay
                // silent.
                Statement::ForStatement(_) | Statement::ForOfStatement(_) if !exhausted => {
                    let lift = self.try_lift_body_loop(stmt, &mut local_scope, &let_symbols);
                    if let Some(fix) = lift.fix() {
                        let fix = fix.to_owned();
                        self.report_unsupported_loop(func, stmt, &fix);
                    }
                }
                Statement::ForStatement(_)
                | Statement::ForInStatement(_)
                | Statement::ForOfStatement(_)
                | Statement::WhileStatement(_)
                | Statement::DoWhileStatement(_)
                | Statement::TryStatement(_)
                | Statement::ThrowStatement(_)
                | Statement::LabeledStatement(_)
                | Statement::BlockStatement(_)
                | Statement::ClassDeclaration(_) => {
                    self.report_unsupported_component_statement(func, stmt);
                }
                _ => {}
            }
        }

        self.finalize_let_bindings(&let_symbols, &mut local_scope);

        if !self.walk.inline_stack.is_empty() {
            self.refuse_capturing_helpers(func, body, &mut local_scope);
        }
        if branches.is_empty() {
            return Err(self.fatal_at(
                DiagnosticCode::ComponentReturnsNoJsx,
                "This component function never returns a JSX expression.".to_owned(),
                func.span,
                "Every component must return a JSX element or fragment to render.",
            ));
        }
        if self.walk.inline_stack.is_empty() {
            // The helpers declared in this body are hoisted into the script
            // module after lowering, when this scope is gone; they read its
            // constants through `scope.root_values`.
            self.scope.root_values = local_scope
                .iter()
                .map(|(name, bound)| {
                    (
                        *name,
                        Bound {
                            value: bound.value.clone(),
                            view: bound.view.unwrap_or(self.scope.view),
                        },
                    )
                })
                .collect();
        }
        // The body's own frame: its constants see each other, the body and
        // the call's props beneath.
        let body_frame = self.push_body_frame(local_scope);
        if let Some(bid) = self.scope.view.body {
            self.scope.bodies[bid.index()].active_frame = Some(body_frame);
        }
        let began = parent.mark();
        let res = self.lower_return_branches(parent, branches);
        if res.is_ok() {
            // Once the JSX is in place: the lifecycle actions go on the node
            // the body rendered, and a `useRef` a setup reads has its node
            // only now. Still inside the frame, so the setups fold against
            // the body's constants and the call's props.
            self.lower_mount_effects(parent, began, mount_effects);
        }
        if let Some(bid) = self.scope.view.body {
            self.scope.bodies[bid.index()].active_frame = None;
        }
        self.pop_frame();
        res
    }

    /// Lowers the screen's component into the one node `UIScreen.root` holds.
    /// A body that renders a single node -- every screen in practice -- is
    /// that node; anything else (`null`, or a ternary between two elements)
    /// is wrapped in a box so the screen still has one root (`RootSlot`).
    fn compile_screen_root(&mut self, func: &'a Function<'a>) -> Result<UINode, CompileError> {
        let mut root = RootSlot::default();
        self.compile_function_body(func, None, &mut Parent::Root(&mut root))?;
        self.walk.current_span = func.span;
        self.walk.inline_frame = 0;
        let root_node = root.finish(self);
        if self.screen.language_tag().to_str().unwrap_or("").is_empty() {
            let root_lang = root_node.language_tag().to_str().unwrap_or("");
            if let Some(canonical) = aether_common::locale_direction::canonicalize_tag(root_lang) {
                self.screen.set_language_tag(&canonical);
            }
        }
        if self.screen.layout_direction() == layout_rust_proto::LayoutDirection::Unspecified
            && root_node.has_layout_style()
        {
            let root_dir = root_node.layout_style().layout_direction();
            if matches!(
                root_dir,
                layout_rust_proto::LayoutDirection::Ltr | layout_rust_proto::LayoutDirection::Rtl
            ) {
                self.screen.set_layout_direction(root_dir);
            }
        }
        Ok(root_node)
    }

    /// When a `.tsx` file has no default-exported screen function (e.g. a shared
    /// component module), lowers each top-level or exported function declaration
    /// so `extract_i18n_usage` still captures `useTranslation()` and `t()` calls (M5.8).
    pub(crate) fn extract_fallback_components(&mut self, program: &'a Program<'a>) {
        if self.components.root.is_some() {
            return;
        }
        for stmt in &program.body {
            match stmt {
                Statement::FunctionDeclaration(func) => {
                    let _ = self.compile_screen_root(func);
                }
                Statement::ExportDeclaration(exp) => {
                    if let Declaration::FunctionDeclaration(func) = &exp.declaration {
                        let _ = self.compile_screen_root(func);
                    }
                }
                _ => {}
            }
        }
        let funcs: Vec<&'a Function<'a>> =
            self.module().functions.declared.values().copied().collect();
        for func in funcs {
            let _ = self.compile_screen_root(func);
        }
    }

    /// Records a fatal diagnostic at `span` in the file being lowered and
    /// hands the message back for the `Err` that unwinds the lowering.
    /// Reports a fatal finding at `span` and returns the abort to propagate:
    /// `return Err(self.fatal_at(..))`.
    fn fatal_at(
        &mut self,
        code: DiagnosticCode,
        message: String,
        span: Span,
        explanation: &str,
    ) -> CompileError {
        let file = self.walk.file_path.to_string_lossy().to_string();
        let diag = AetherDiagnostic::fatal_code(code, message, file)
            .with_explanation(explanation)
            .with_span(self.resolve_source_span(
                span.start as usize,
                span.end.saturating_sub(span.start) as usize,
            ));
        self.sink.push(diag);
        CompileError::Aborted
    }

    /// Reports an error at `span` in the file being lowered and goes on:
    /// the output is wrong in the way `message` says, `parity` and `strict`
    /// refuse it, `permissive` ships it. Pushed once per distinct finding
    /// (`push_diagnostic_once`), since a component inlined at several call
    /// sites is lowered once per site.
    fn error_at(
        &mut self,
        code: DiagnosticCode,
        message: String,
        span: Span,
        explanation: &str,
        suggested_fix: &str,
    ) {
        let file = self.walk.file_path.to_string_lossy().to_string();
        let diag = AetherDiagnostic::error_code(code, message, file)
            .with_explanation(explanation)
            .with_suggested_fix(suggested_fix)
            .with_span(self.resolve_source_span(
                span.start as usize,
                span.end.saturating_sub(span.start) as usize,
            ));
        self.push_diagnostic_once(diag);
    }

    /// Reports a warning at `span` in the file being lowered and goes on:
    /// the output is well defined but may not be what the author meant;
    /// only `strict` refuses it. Deduplicated like [`Self::error_at`].
    fn warning_at(
        &mut self,
        code: DiagnosticCode,
        message: String,
        span: Span,
        explanation: &str,
        suggested_fix: &str,
    ) {
        let file = self.walk.file_path.to_string_lossy().to_string();
        let diag = AetherDiagnostic::warning_code(code, message, file)
            .with_explanation(explanation)
            .with_suggested_fix(suggested_fix)
            .with_span(self.resolve_source_span(
                span.start as usize,
                span.end.saturating_sub(span.start) as usize,
            ));
        self.push_diagnostic_once(diag);
    }

    /// Warns that hook `hook` at `span` is called after an early-return
    /// guard. The compiler still declares it -- state is per component, not
    /// per render -- but in React the hook would be skipped on renders that
    /// return early, so the component breaks the Rules of Hooks.
    fn report_hook_after_guard(&mut self, hook: &str, span: Span) {
        self.warning_at(
            DiagnosticCode::UnsupportedComponentStatement,
            format!("`{hook}` is called after an early `return`, so it does not run on every render (Rules of Hooks)."),
            span,
            RULES_OF_HOOKS_EXPLANATION,
            RULES_OF_HOOKS_FIX,
        );
    }

    /// Reports hook `hook` at `span`, called inside an `if`/`switch`
    /// branch: it is not lowered as a hook, so its state or effect is never
    /// declared and whatever reads it renders nothing.
    fn report_hook_in_branch(&mut self, hook: &str, span: Span) {
        self.error_at(
            DiagnosticCode::UnsupportedComponentStatement,
            format!("`{hook}` is called inside a conditional branch and is not lowered: hooks must be called at the top level of the component (Rules of Hooks)."),
            span,
            RULES_OF_HOOKS_EXPLANATION,
            RULES_OF_HOOKS_FIX,
        );
    }

    /// Reports `error[AE1071]` for `stmt`, a statement at the top level of
    /// `func`'s body that [`Self::lower_function_body`] skips. The span is
    /// the statement's keyword, so the finding does not quote a whole `if`.
    fn report_unsupported_component_statement(
        &mut self,
        func: &'a Function<'a>,
        stmt: &'a Statement<'a>,
    ) {
        let component = match &func.id {
            Some(id) => format!("`{}`", id.name),
            None => "this component".to_owned(),
        };
        self.report_unsupported_body_statement(&component, "component bodies", stmt);
    }

    /// AE1071 for a top-level loop of `func` that [`Self::try_lift_body_loop`]
    /// could not lift, with `fix` saying why and what to write instead.
    fn report_unsupported_loop(
        &mut self,
        func: &'a Function<'a>,
        stmt: &'a Statement<'a>,
        fix: &str,
    ) {
        let owner = match &func.id {
            Some(id) => format!("`{}`", id.name),
            None => "this component".to_owned(),
        };
        let span = stmt.span();
        self.error_at(
            DiagnosticCode::UnsupportedComponentStatement,
            format!("`for` at the top level of {owner} is skipped. {fix} Until it is rewritten, nothing inside this `for` runs or renders."),
            Span::new(span.start, span.start.saturating_add(3)),
            UNSUPPORTED_COMPONENT_STATEMENT_EXPLANATION,
            fix,
        );
    }

    /// AE1071 for a statement at the top level of a component or of a
    /// custom hook inlined into one: `owner` names the body ("`Card`",
    /// "custom hook `useCounter`") and `bodies` the kind ("component
    /// bodies").
    pub(super) fn report_unsupported_body_statement(
        &mut self,
        owner: &str,
        bodies: &str,
        stmt: &'a Statement<'a>,
    ) {
        let (kind, fix) = match stmt {
            Statement::IfStatement(_) => ("if", CONDITION_IN_JSX_FIX),
            Statement::SwitchStatement(_) => ("switch", CONDITION_IN_JSX_FIX),
            Statement::ForStatement(_)
            | Statement::ForInStatement(_)
            | Statement::ForOfStatement(_) => ("for", LOOP_IN_JSX_FIX),
            Statement::WhileStatement(_) => ("while", LOOP_IN_JSX_FIX),
            Statement::DoWhileStatement(_) => ("do", LOOP_IN_JSX_FIX),
            Statement::TryStatement(_) => ("try", INTO_HANDLER_FIX),
            Statement::ThrowStatement(_) => ("throw", INTO_HANDLER_FIX),
            Statement::LabeledStatement(_) => ("labeled statement", INTO_HANDLER_FIX),
            Statement::BlockStatement(_) => ("block", INTO_HANDLER_FIX),
            Statement::ClassDeclaration(_) => ("class", "Declare the class at module scope."),
            _ => return,
        };
        let message = if kind == "class" {
            format!("A `class` declared at the top level of {owner} is not hoisted into the script module.")
        } else {
            format!("`{kind}` at the top level of {owner} is skipped: {bodies} do not support imperative control flow, so nothing inside this `{kind}` runs or renders.")
        };
        let span = stmt.span();
        let head = match kind {
            "block" => 1,
            "labeled statement" => span.end.saturating_sub(span.start),
            keyword => keyword.len() as u32,
        };
        self.error_at(
            DiagnosticCode::UnsupportedComponentStatement,
            message,
            Span::new(span.start, span.start.saturating_add(head)),
            UNSUPPORTED_COMPONENT_STATEMENT_EXPLANATION,
            fix,
        );
    }

    /// The `sandbox` keywords HTML defines, lower-case. The attribute is a
    /// set of ASCII case-insensitive tokens; a browser ignores any other
    /// token, silently, and the web SSR enforces a safe-token allowlist on an
    /// untrusted route by comparing tokens -- so the value is written
    /// in the one spelling everything downstream matches.
    const SANDBOX_TOKENS: [&'static str; 14] = [
        "allow-downloads",
        "allow-forms",
        "allow-modals",
        "allow-orientation-lock",
        "allow-pointer-lock",
        "allow-popups",
        "allow-popups-to-escape-sandbox",
        "allow-presentation",
        "allow-same-origin",
        "allow-scripts",
        "allow-storage-access-by-user-activation",
        "allow-top-navigation",
        "allow-top-navigation-by-user-activation",
        "allow-top-navigation-to-custom-protocols",
    ];

    fn get_callee_path<'e>(&self, callee: &'e Expression<'e>) -> CalleePath<'e> {
        let mut res = CalleePath::default();
        let mut current = callee.without_parentheses();
        loop {
            if let Expression::ChainExpression(chain) = current {
                match &chain.expression {
                    ChainElement::StaticMemberExpression(mem) => {
                        if res.len < 8 {
                            res.parts[res.len] = mem.property.name.as_str();
                            res.len += 1;
                        }
                        current = mem.object.without_parentheses();
                        continue;
                    }
                    _ => break,
                }
            } else if let Some(mem) = current.as_member_expression() {
                if let Some(prop) = mem.static_property_name() {
                    if res.len < 8 {
                        res.parts[res.len] = prop;
                        res.len += 1;
                    }
                    current = mem.object().without_parentheses();
                    continue;
                } else {
                    break;
                }
            }
            break;
        }
        if let Expression::Identifier(ident) = current {
            if res.len < 8 {
                res.parts[res.len] = ident.name.as_str();
                res.len += 1;
            }
            res.parts[..res.len].reverse();
            res
        } else {
            CalleePath::default()
        }
    }
}

/// The explanation every `AE1071` carries.
const UNSUPPORTED_COMPONENT_STATEMENT_EXPLANATION: &str = "Component bodies are lowered statically at compile time. Only hooks, `const` and `let` declarations, assignments and `if` branches over those `let`s, accumulator and `push` loops (lowered to `reduce`), helper functions, and the top-level `return` statement are processed.";
const CONDITION_IN_JSX_FIX: &str = "Move the condition into JSX (`{cond ? <A /> : <B />}` or `{cond && <A />}`), or move the logic into a handler or helper function.";
const LOOP_IN_JSX_FIX: &str = "Render lists with `items.map(item => <Row />)` in JSX, or move the loop into a handler or helper function.";
const INTO_HANDLER_FIX: &str = "Move this statement into an event handler or helper function.";

/// Why a hook has to be called unconditionally, for the Rules-of-Hooks
/// findings.
const RULES_OF_HOOKS_EXPLANATION: &str = "React's Rules of Hooks require every hook to be called unconditionally, in the same order, at the top level of the component -- never inside an `if`/`switch` branch or after an early `return`. The compiler declares state and effects once per component from its top-level hook calls.";
const RULES_OF_HOOKS_FIX: &str = "Move the hook call to the top of the component body, before any `if`/`switch` guard, and branch on its result instead.";

/// The name of the hook `init` calls -- `useState(..)` or
/// `React.useState(..)`, any `use` followed by an upper-case letter -- or
/// `None` when it is not a hook call.
fn hook_call_name<'e>(init: &'e Expression<'_>) -> Option<&'e str> {
    let Expression::CallExpression(call) = init.without_parentheses() else {
        return None;
    };
    let name = match call.callee.without_parentheses() {
        Expression::Identifier(id) => id.name.as_str(),
        Expression::StaticMemberExpression(mem) if matches!(mem.object.without_parentheses(), Expression::Identifier(o) if o.name == "React") => {
            mem.property.name.as_str()
        }
        _ => return None,
    };
    let rest = name.strip_prefix("use")?;
    rest.chars().next().is_some_and(|c| c.is_ascii_uppercase()).then_some(name)
}

/// The entry-point shapes the in-crate tests are written against, in
/// `lower/test_support.rs`; re-exported so `lib.rs`'s tests and the
/// tests module below share one set.
#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
pub(crate) use test_support::*;

/// The unit tests, in `lower/tests.rs`: a child module, so `use super::*`
/// there sees everything in this file.
#[cfg(test)]
mod tests;

/// The script tier (Stage 4): handler payloads and the script module folded
/// from a copy of the source tree and printed by `oxc_codegen`, in
/// `lower/script.rs` and `lower/script/`; a child module for the same
/// reason as `tests`.
mod script;
pub use script::host_functions::{compile_web_custom_plugin, compile_web_host_functions};
use script::ModuleStatement;

/// Which functions are components and which are helpers (plan item 1.14),
/// in `lower/components.rs`; a child module for the same reason.
mod components;
use components::{Components, Helpers, SpreadShape};

/// Typed native commands (`try_parse_typed_command` and everything it calls),
/// in `lower/commands.rs`; a child module for the same reason as `tests`.
mod commands;

/// The command table (Stage 5.2): every callee spelling of a native command
/// and the options object of each, in `lower/command_table.rs`; a child
/// module for the same reason as `tests`.
mod command_table;

/// Attribute lowering (`apply_attribute`, `apply_attribute_kv` and the
/// validation-rule helpers), in `lower/attrs.rs`; a child module for the
/// same reason as `tests`.
mod attrs;
use attrs::*;

/// The attribute table (Stage 5.3): one row per static attribute of the
/// primitives -- the kind of value it takes and the field write it means --
/// in `lower/attr_table.rs`; a child module for the same reason.
mod attr_table;

/// `className` resolution (`ClassList`, `resolve_class_list`, the
/// `class_expr` carry and the `AE1077` finding), in
/// `lower/class_names.rs`; a child module for the same reason as `tests`.
/// Split out of `attrs.rs` because a class list is the one attribute position
/// where every operand is text, so it reads forms -- `+` as concatenation, a
/// template literal -- that the general attribute path must not.
mod class_names;
use class_names::*;

/// Handler lowering (`lower_handler`, `LoweredAction`) and the one emit
/// site (`emit_action`), in `lower/actions.rs`; a child module for the
/// same reason as `tests`.
mod actions;
use actions::*;

/// Style lowering (`apply_style_expression`, the stylesheet extraction and
/// the style writers), in `lower/styles.rs`; a child module for the same
/// reason as `tests`.
mod styles;
use styles::*;

/// Repeaters (`lower_call_expression`, `resolve_repeater_filter` and the
/// filter-predicate readers), in `lower/repeater.rs`; a child module for
/// the same reason as `tests`.
mod repeater;
use repeater::*;

/// Build-time evaluation of constants (`resolve_static_array_elements`,
/// `resolve_static_object_entries`, `static_member_of`, `bound_truthiness`),
/// in `lower/static_eval.rs`; a child module for the same reason as `tests`.
mod static_eval;
use static_eval::*;

/// Element lowering (`lower_host_element`, children, text), in
/// `lower/element.rs`; a child module for the same reason as `tests`.
mod element;
use element::*;

/// JSX lookup tables, render-helper / component call expressions in JSX child
/// position, and nested-JSX expression detection, in `lower/jsx_lookup.rs`.
mod jsx_lookup;

/// Built-in components and their `NodeType`s (`lower_builtin_component`,
/// `is_component_node_type`, `is_stack_layout`), in `lower/builtins.rs`.
mod builtins;
use builtins::*;

/// `<picture>` sources as `image_sources` (`lower_picture_sources`), in
/// `lower/picture.rs`.
mod picture;

/// 2D graphics lowering (`lower_svg_node`, `lower_svg_element`,
/// `lower_canvas_node`), in `lower/graphics.rs`.
mod graphics;

/// How the tree is built (Stage 5.6): top-down and in place, through
/// `Parent`, `emit` and `RootSlot`, in `lower/tree.rs`; a child module
/// for the same reason.
mod tree;
use tree::*;

/// Hook lowering (`HookDecl`, `parse_hook`, `record_hook`, the metadata
/// export and the seed folding), in `lower/hooks.rs`; a child module
/// for the same reason as `tests`.
mod hooks;
use hooks::*;

/// Custom hook inlining (`try_inline_custom_hook`), in
/// `lower/custom_hooks.rs`; split out of `lower/hooks.rs`.
mod custom_hooks;

/// Mount effects (`useEffect(fn, [])` to the component's lifecycle scope, or
/// inside a repeater row to the row node's `onAppear` / `onDisappear`
/// actions) and AE2107 for the hook calls not lowered, in `lower/mount.rs`; a
/// child module for the same reason as `tests`.
mod mount;
use mount::*;

/// Lifecycle scopes (`UIScreen.lifecycle_scopes`), in `lower/lifecycle.rs`.
mod lifecycle;
use lifecycle::*;

/// Imports (`process_import_declaration`, `parse_module`,
/// `bind_module_imports`), in `lower/modules.rs`; a child module for the
/// same reason as `tests`.
mod modules;
use modules::*;

/// Validation (the statement/expression walk, the JSX attribute and element
/// checks, the identifier audit), in `lower/validate.rs`; a child module
/// for the same reason as `tests`.
mod validate;
use validate::Audit;

/// Prop and local binding scopes (`Body`, `push_body_frame`,
/// `push_call_frame`, `bound`, `within_view`, `bind_component_params`), in
/// `lower/props.rs`; a child module for the same reason as `tests`.
mod props;
use props::*;

/// The symbol table (`Binding`, `ModuleSymbols`, `classify`, `binding_of_in`,
/// `binding_named`; plan item 3.2), in `lower/symbols.rs`; a child
/// module for the same reason as `tests`.
mod symbols;
use symbols::*;

/// Render-snapshot analysis (`stale_read_keys`): which state keys a handler
/// reads after a setter wrote them, and so must read as the value the
/// handler started with, as React's render closure does; in
/// `lower/snapshot.rs`, shared by the typed and script tiers.
mod snapshot;

/// Inline character-range styled text lowering (`try_lower_static_inline_styled_runs`),
/// in `lower/styled_runs.rs`.
mod styled_runs;
mod trans;

/// Server action endpoint transports from `aether_app_config.json`
/// (`stamp_endpoint_transport`), in `lower/endpoints.rs`.
mod endpoints;

/// Statement-block, helper-inlining, and promise-chain command lowering,
/// in `lower/blocks.rs`.
mod blocks;

/// What a handler runs after it waits -- an `await`ed command, a
/// `confirm()` answer -- as continuation lists, plus prop callbacks and
/// dropped `console.*` calls (`lower/continuations.rs`).
mod continuations;

/// The thrown message of a `fetch` ok-check (`lower/fetch_errors.rs`).
mod fetch_errors;

/// `try` / `catch` / `finally` lowered onto continuations (`lower/try_catch.rs`).
mod try_catch;

/// Loops over a runtime list as `FOR_EACH` (`lower/loops.rs`).
mod loops;

/// Top-level component-body loops lifted into `reduce` (`lower/body_loops.rs`).
mod body_loops;

/// Alerts, confirms and their buttons, and dialog controls (`lower/dialog.rs`).
mod dialog;

/// `<Tabs>`, `<TabList>`, `<Tab>` and `<TabPanel>` (`lower/tabs.rs`).
mod tabs;

/// How call arguments become command fields or findings (`lower/command_args.rs`).
mod command_args;

/// Agent tools (`useTool`) and MCP App embeds (`<McpApp>`), in `lower/agents.rs`.
mod agents;
/// Scroll-linked state hooks and their paint-only check (`lower/scroll_link.rs`).
mod collapsing_header;
/// Declarative CEL `DerivedBinding` materialization (`lower/derived_cel.rs`).
mod derived_cel;
/// Normalized entity mutations (`lower/entities.rs`).
mod entities;
/// Media controls lowered to `MEDIA_CONTROL` (`lower/media.rs`).
mod media;
/// Native views drawn at build time by their package's compiler (`lower/native_view_aot.rs`).
mod native_view_aot;
mod scroll_link;
pub(crate) mod scroll_transition;

/// Compile-time i18n message catalog and `useTranslation` scope (`lower/i18n.rs`, M5.5).
pub mod i18n;
pub use i18n::ExtractedI18nUsage;
pub(crate) use i18n::*;

/// Whether `stmt` declares a function named after an ambient hook the compiler supplies
/// (`useWindowDimensions`, `useMedia`, `useMediaQuery`): a model's "mock" of a built-in that
/// calls already bypass.
fn declares_ambient_hook_stand_in(stmt: &Statement<'_>) -> bool {
    const AMBIENT: &[&str] = &["useWindowDimensions", "useMedia", "useMediaQuery"];
    match stmt {
        Statement::FunctionDeclaration(func) => {
            func.id.as_ref().is_some_and(|id| AMBIENT.contains(&id.name.as_str()))
        }
        Statement::VariableDeclaration(decl) => {
            !decl.declarations.is_empty()
                && decl.declarations.iter().all(|d| {
                    matches!(&d.id, BindingPattern::BindingIdentifier(id)
                        if AMBIENT.contains(&id.name.as_str()))
                        && matches!(
                            d.init.as_ref().map(|e| e.get_inner_expression()),
                            Some(
                                Expression::ArrowFunctionExpression(_)
                                    | Expression::FunctionExpression(_)
                            )
                        )
                })
        }
        _ => false,
    }
}

impl<'a> Lowerer<'a> {
    fn try_register_custom_media_hook(&mut self, stmt: &'a Statement<'a>) -> bool {
        fn inspect_callable<'a>(
            name: &str,
            params: &FormalParameters<'a>,
            body_span: Span,
            source: &str,
        ) -> Option<(String, CustomMediaHookSpec)> {
            if !Lowerer::is_custom_hook_name(name) {
                return None;
            }
            let start = body_span.start as usize;
            let end = (body_span.end as usize).min(source.len());
            if start >= end {
                return None;
            }
            let body_src = &source[start..end];
            let has_state_and_effect = body_src.contains("useState")
                && (body_src.contains("useEffect") || body_src.contains("useLayoutEffect"));
            let has_viewport_check =
                body_src.contains("matchMedia") || body_src.contains("innerWidth");
            if !has_state_and_effect || !has_viewport_check {
                return None;
            }
            let feature = if body_src.contains("max-width")
                || body_src.contains("innerWidth <")
                || body_src.contains("innerWidth<")
            {
                "max-width"
            } else {
                "min-width"
            };
            let mut default_px = None;
            let mut default_query = None;
            if let Some(first_param) = params.items.first() {
                if let Some(init) = first_param.initializer.as_deref() {
                    match init.without_parentheses() {
                        Expression::NumericLiteral(n) => default_px = Some(n.value as i64),
                        Expression::StringLiteral(s) => {
                            default_query = Some(s.value.to_string());
                        }
                        _ => {}
                    }
                }
            }
            Some((name.to_string(), CustomMediaHookSpec { feature, default_px, default_query }))
        }

        let source = self.graph.route_source;
        match stmt {
            Statement::FunctionDeclaration(func) => {
                let (Some(id), Some(body)) = (&func.id, &func.body) else {
                    return false;
                };
                if let Some((name, spec)) =
                    inspect_callable(id.name.as_str(), &func.params, body.span, source)
                {
                    self.state.custom_media_hooks.insert(name, spec);
                    return true;
                }
                false
            }
            Statement::VariableDeclaration(decl) if decl.declarations.len() == 1 => {
                let d = &decl.declarations[0];
                let BindingPattern::BindingIdentifier(id) = &d.id else {
                    return false;
                };
                let Some(init) = d.init.as_ref().map(|e| e.get_inner_expression()) else {
                    return false;
                };
                let (params, body_span) = match init {
                    Expression::ArrowFunctionExpression(arrow) => {
                        (&arrow.params, arrow.body.span())
                    }
                    Expression::FunctionExpression(func) => {
                        let Some(body) = &func.body else { return false };
                        (&func.params, body.span)
                    }
                    _ => return false,
                };
                if let Some((name, spec)) =
                    inspect_callable(id.name.as_str(), params, body_span, source)
                {
                    self.state.custom_media_hooks.insert(name, spec);
                    return true;
                }
                false
            }
            _ => false,
        }
    }
}

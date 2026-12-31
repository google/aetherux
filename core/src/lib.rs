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

#[cfg(all(
    feature = "uniffi_bindings",
    any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
))]
uniffi::setup_scaffolding!("aether_client_core_shared");

#[cfg(all(target_os = "macos", not(test)))]
#[no_mangle]
#[allow(non_upper_case_globals)]
pub static the_binary_owner_needs_to_consent_to_rust_see_go_slash_rust_dash_usage_dash_control:
    i32 = 1;

#[cfg(test)]
pub extern crate aether_web_ssr;
#[cfg(not(test))]
pub mod aether_web_ssr {
    pub use crate::aether_build_version;
    pub use crate::expr_rust_proto;
    pub use crate::layout_rust_proto;
    pub use crate::repository_bundle_rust_proto;
}
pub use ::protobuf::{Parse as ProtoParse, Serialize as ProtoSerialize};

pub extern crate expr_rust_proto;
pub extern crate layout_rust_proto;
pub extern crate repository_bundle_rust_proto;

use expr_rust_proto as expr_proto;
use layout_rust_proto as layout_proto;

/// The channel a node's evaluated `class_expr` is parked on, beside the
/// attributes its state bindings evaluate to.
///
/// Deliberately not `class`/`className`: those two *replace* a node's class
/// list in [`AetherHostState::remerge_node_classes`], and a class expression
/// is a delta over `class_selectors`. The `__ae_` prefix is what keeps it out
/// of the attributes that reach a node. Nothing outside this crate ever sees
/// the name -- the value is folded into `class_selectors` before a renderer
/// reads the node, and the patch announcing it says `class`.
pub(crate) const ATTR_CLASS_EXPR: &str = "__ae_class_expr";

/// Binding name carrying a rich-text node's evaluated `formatMessageRuns(...)`
/// JSON; [`apply_attributes_to_proto_node`] turns it into `styled_runs`.
pub(crate) const ATTR_RICH_RUNS: &str = aether_common::constants::ATTR_RICH_RUNS;

/// Binding name carrying a text node's dynamic attributed string (its text and
/// runs as one value); [`apply_attributes_to_proto_node`] lays it out into
/// `text_value` and `styled_runs` (`aether_common::attributed`).
pub(crate) const ATTR_ATTRIBUTED: &str = aether_common::constants::ATTR_ATTRIBUTED;

/// Binding name carrying a text node's bound truncation indicator text;
/// [`apply_attributes_to_proto_node`] writes it into `truncation_indicator`.
pub(crate) const ATTR_TRUNCATION_TEXT: &str = aether_common::constants::ATTR_TRUNCATION_TEXT;

/// Prefix of the `run:<binding_id>:<field>` bindings that
/// [`apply_attributes_to_proto_node`] writes into the matching styled runs.
pub(crate) const RUN_BINDING_PREFIX: &str = aether_common::constants::RUN_BINDING_PREFIX;

/// The state binding `{cond && <X/>}` and ternaries lower to (the JSX
/// compiler's `guard_node`; the Markdown and Kotlin compilers emit it too).
/// [`apply_attributes_to_proto_node`] folds it into the node's typed `hidden`,
/// which both native renderers skip together with the subtree, so neither
/// renderer has to know the binding exists. Web reads the binding itself.
pub(crate) const ATTR_CONDITIONAL_RENDER: &str = "conditional_render";

/// Whether an evaluated `conditional_render` value keeps its node rendered.
///
/// The web runtime's `isTruthy` (`attr_spec.ts`) -- `""`, `"false"` and `"0"`
/// are off -- plus the text `coerce_to_string` gives JavaScript's remaining
/// falsy values, so a condition over a missing key hides rather than shows.
/// The prefix of a state binding key that turns class `NAME` on while its
/// value is truthy (`aether_styles::CLASS_BINDING_PREFIX`).
pub(crate) const CLASS_BINDING_PREFIX: &str = "class=";

/// Prefix of the evaluated-attribute key a `StyleOverride` is tracked under, followed by its
/// `StyleField` number (`__ae_so_60` for `background`). Never an attribute to set on the node:
/// [`AetherHostState::apply_style_and_attrs`] applies it, typed, after the set.
pub(crate) use aether_style_kv::ATTR_STYLE_OVERRIDE_PREFIX;

/// Borrowed evaluated-attribute key of a `StyleOverride` for `field`.
pub(crate) fn style_override_attr_str(field: layout_rust_proto::StyleField) -> &'static str {
    static TABLE: std::sync::OnceLock<[String; 128]> = std::sync::OnceLock::new();
    let idx = i32::from(field);
    if (0..128).contains(&idx) {
        let table = TABLE
            .get_or_init(|| std::array::from_fn(|i| format!("{ATTR_STYLE_OVERRIDE_PREFIX}{i}")));
        table[idx as usize].as_str()
    } else {
        ""
    }
}

/// The evaluated-attribute key of a `StyleOverride` for `field`.
pub(crate) fn style_override_attr(field: layout_rust_proto::StyleField) -> String {
    let s = style_override_attr_str(field);
    if !s.is_empty() {
        s.to_string()
    } else {
        format!("{ATTR_STYLE_OVERRIDE_PREFIX}{}", i32::from(field))
    }
}

pub(crate) fn conditional_render_is_on(value: &str) -> bool {
    !matches!(value, "" | "false" | "0" | "null" | "undefined" | "NaN")
}

pub use ::aether_build_version;

pub use repository_bundle_rust_proto::{
    ProtoLayoutTemplate, ProtoLayoutTemplateView, ProtoRepositoryBundle, ProtoRepositoryBundleView,
    ProtoStylesheet, ProtoStylesheetView, ProtoWebLayoutTemplate, ProtoWebLayoutTemplateView,
    ProtoWebSlotFragment, ProtoWebSlotFragmentView,
};

pub use expr_proto::{
    constant::ConstantKindOneof,
    expr::{
        Call as ProtoCall, CallView as ProtoCallView, Comprehension as ProtoComprehension,
        ComprehensionView as ProtoComprehensionView, CreateList as ProtoList,
        CreateListView as ProtoListView, ExprKindOneof, Ident as ProtoIdent,
        IdentView as ProtoIdentView, Select as ProtoSelect, SelectView as ProtoSelectView,
    },
    Constant as ProtoConstant, ConstantView as ProtoConstantView, Expr as ProtoExpr,
    ExprView as ProtoExprView,
};

pub use layout_proto::{
    BatchParams, BatchParamsView, ColorValue, ColorValueView, DesignToken, DesignTokenView,
    DesignTokens, DesignTokensView, DimensionValue, DimensionValueView, EntitySet,
    EntitySet as ProtoEntitySet, InsertNode as ProtoInsertNode, LayoutResponse,
    LayoutResponse as ProtoLayoutResponse, LiteralValue as ProtoLiteralValue, PatchOpType,
    PluginCall, RemoveNode as ProtoRemoveNode, ScriptExecutionResponse, SerializeFormParams,
    SerializeFormParamsView, StateDelta, StateDelta as ProtoStateDelta, StatePatchOperation,
    StatePatchOperation as ProtoStatePatchOperation, SyncTriggerType, TreePatch as ProtoTreePatch,
    TreePatches as ProtoTreePatches, UINode, UINode as ProtoUiNode, UINodeView, UIScreen,
    UIScreen as ProtoUiScreen, UpdateNode as ProtoUpdateNode,
};

pub fn literal_value_to_string(v: &layout_proto::LiteralValueView<'_>) -> String {
    if v.has_string_value() {
        v.string_value().to_str().unwrap_or("").to_string()
    } else if v.has_int_value() {
        format!("{}", v.int_value())
    } else if v.has_double_value() {
        format!("{}", v.double_value())
    } else if v.has_bool_value() {
        format!("{}", v.bool_value())
    } else {
        String::new()
    }
}

pub fn encode_uri_component(s: &str) -> String {
    const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len() * 3);
    for &b in s.as_bytes() {
        match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(b as char),
            byte => {
                out.push('%');
                out.push(HEX_DIGITS[(byte >> 4) as usize] as char);
                out.push(HEX_DIGITS[(byte & 0x0f) as usize] as char);
            }
        }
    }
    out
}

extern crate arc_swap;
extern crate crossbeam_queue;
pub extern crate regex_lite as regex;
use crossbeam_queue::SegQueue;
use std::collections::HashMap;
use std::sync::Mutex;

// Diagnostics facade.
//
// Every diagnostic in this crate goes through `aether_debug!` / `aether_warn!`
// rather than `println!`/`eprintln!`: state *values* never reach a log line,
// only keys, counts and error strings. With the `log_diag` feature the macros
// forward to the `log` crate at `debug`/`warn` level so the host decides where
// (and whether) they land; without it they compile to a type-check of their
// arguments and nothing else. The feature is on for the iOS targets; the
// Android targets pick it up once the `log` crate is added
// to their `deps`.
#[cfg(feature = "log_diag")]
macro_rules! aether_debug {
    ($($arg:tt)*) => { ::log::debug!($($arg)*) };
}
#[cfg(not(feature = "log_diag"))]
macro_rules! aether_debug {
    ($($arg:tt)*) => {{
        #[cfg(target_os = "android")]
        $crate::platform_log::aether_log($crate::platform_log::LogLevel::Debug, ::std::format_args!($($arg)*));
        #[cfg(not(target_os = "android"))]
        let _ = ::std::format_args!($($arg)*);
    }};
}
#[cfg(feature = "log_diag")]
macro_rules! aether_warn {
    ($($arg:tt)*) => { ::log::warn!($($arg)*) };
}
#[cfg(not(feature = "log_diag"))]
macro_rules! aether_warn {
    ($($arg:tt)*) => {{
        #[cfg(target_os = "android")]
        $crate::platform_log::aether_log($crate::platform_log::LogLevel::Warn, ::std::format_args!($($arg)*));
        #[cfg(not(target_os = "android"))]
        let _ = ::std::format_args!($($arg)*);
    }};
}

#[macro_use]
pub mod platform_log;

/// Destruction of large batches of dead data -- the registrations of a removed list's items, a
/// replaced tree's arenas, invalidated solves -- off the calling thread.
///
/// Removing a 1,000-row list frees tens of thousands of small allocations; doing that on the UI
/// thread made a clear cost as much as the update itself. The work moves to one background
/// thread, `AetherDrop` (so it is still accounted as the app's CPU), in batches: one channel
/// send per call, whatever the batch holds. Where threads are unavailable it drops inline.
pub(crate) mod deferred_drop {
    use std::sync::mpsc::Sender;
    use std::sync::{Mutex, OnceLock};

    type Batch = Box<dyn Send>;

    fn sender() -> Option<&'static Mutex<Sender<Batch>>> {
        static SENDER: OnceLock<Option<Mutex<Sender<Batch>>>> = OnceLock::new();
        SENDER
            .get_or_init(|| {
                if cfg!(target_arch = "wasm32") {
                    return None;
                }
                let (tx, rx) = std::sync::mpsc::channel::<Batch>();
                std::thread::Builder::new()
                    .name("AetherDrop".into())
                    .spawn(move || {
                        // Each received batch is dropped at the end of its iteration.
                        for _batch in rx {}
                    })
                    .ok()
                    .map(|_| Mutex::new(tx))
            })
            .as_ref()
    }

    /// Drops `value` on the `AetherDrop` thread (inline when it cannot run).
    pub(crate) fn defer_drop<T: Send + 'static>(value: T) {
        if let Some(tx) = sender() {
            let sent = match tx.lock() {
                Ok(tx) => tx.send(Box::new(value)),
                Err(poisoned) => poisoned.into_inner().send(Box::new(value)),
            };
            // A closed channel hands the batch back; it then drops here.
            drop(sent);
        }
    }
}

pub mod boa_runtime;
pub mod constants;
pub mod kernels_2d;
#[cfg(feature = "boa_scripting")]
pub mod script_kernels;
pub mod script_module_wire;
pub mod script_modules;
pub use boa_runtime::BoaRuntime;

/// The cursor format shared by the Android (JNI) and Apple (UniFFI) SDKs.
#[cfg(not(target_arch = "wasm32"))]
pub mod cursor_codec;
/// UniFFI entry points that let the Swift SDK stay protobuf-runtime-free.
#[cfg(not(target_arch = "wasm32"))]
pub mod proto_cursor;
#[cfg(not(target_arch = "wasm32"))]
pub mod upb_node_tree;
#[cfg(not(target_arch = "wasm32"))]
pub mod upb_parser;

/// Agent tools (`useTool`): the catalog, guards, argument mapping and results shared by
/// AppFunctions, App Intents, Flutter and Windows.
#[cfg(not(target_arch = "wasm32"))]
pub mod agent_tools;
pub mod app_fonts;
pub mod ast_evaluator;
pub mod canvas2d;
/// Layout solver adapter: cascaded nodes → `ComputedLayout` (Phase 2b).
#[cfg(not(target_arch = "wasm32"))]
pub mod computed;
pub mod entity_arena;
/// FastText HarfBuzz (`rustybuzz`) shaper & line-breaker for Android `Canvas.drawGlyphs` (Phase 4).
#[cfg(not(target_arch = "wasm32"))]
pub mod fast_text;
pub mod flat_icon;
pub mod flat_ops;
#[cfg(not(target_arch = "wasm32"))]
pub mod flat_paint;
#[cfg(not(target_arch = "wasm32"))]
pub mod flat_scene;
pub mod host_events;
#[cfg(feature = "host_resolver")]
pub mod host_resolver;
/// Layout solver FFI driver shared by the JNI and C entry points (Phase 3).
#[cfg(not(target_arch = "wasm32"))]
pub mod layout_ffi;
/// Native streamed layouts: frame scanning and streamed suspense state (STATE_SEMANTICS.md §27).
#[cfg(not(target_arch = "wasm32"))]
pub mod layout_stream;
/// `UpbNodeTree` adapter for the shared lazy-scroll planner (`core/lazy_scroll`).
#[cfg(not(target_arch = "wasm32"))]
pub mod lazy_scroll_host;
/// Lifecycle scopes: guards, mount/unmount order and the pass API (STATE_SEMANTICS.md §11.1).
#[cfg(not(target_arch = "wasm32"))]
pub mod lifecycle;
/// MCP App embeds: the embed table, resolution checks and the SEP-1865 host bridge.
#[cfg(not(target_arch = "wasm32"))]
pub mod mcp_apps;
pub mod media_session;
pub mod playback;
pub mod pre_derived_cache;
pub mod proto_schema;
pub mod proto_wire;
/// Visibility crossings and visibility groups (STATE_SEMANTICS.md §11, §15).
pub mod scroll_primitives;
pub mod text_metrics;
pub mod token_resolver;
/// Declarative transitions: curves, timing, batch end (STATE_SEMANTICS.md §17).
pub mod transitions;
pub mod visibility;

#[cfg(jni)]
pub mod jni_bridge;

// The two accessor surfaces are mutually exclusive by platform: Android
// reaches the tree over JNI, Apple platforms over the C ABI. They are gated
// against each other rather than both compiled everywhere because
// `#[no_mangle] extern "C"` symbols are export-rooted in a cdylib -- they
// survive `--gc-sections` and `-Cstrip=symbols`, so an ungated C ABI would
// ship ~400 unreachable exports inside the size-tuned Android `.so`.

/// Generated from layout.proto by tools/gen_node_accessors.py.
#[cfg(not(jni))]
#[allow(non_snake_case, clippy::missing_safety_doc)]
pub mod c_node_accessors {
    use crate::aether_web_ssr;
    include!(env!("C_NODE_ACCESSORS_RS"));
}
#[cfg(jni)]
#[allow(non_snake_case, clippy::missing_safety_doc)]
pub mod jni_node_accessors {
    use crate::aether_web_ssr;
    include!(env!("JNI_NODE_ACCESSORS_RS"));
}

/// Hand-written tree navigation; the generated accessors cover field reads.
#[cfg(not(jni))]
pub mod c_bridge;
#[cfg(not(jni))]
pub mod c_node_tree;
#[cfg(not(jni))]
pub mod c_script_modules;
#[cfg(jni)]
pub mod jni_node_tree;

/// Links screens that tests build by hand, the way the bundler links compiled ones.
///
/// The core styles nodes only through the linked `StyleTable`; a node's inline `layout_style` /
/// `hover_style` / `active_style` is not a styling path. A test that assembles a screen in code
/// takes [`test_link::lock`] and passes the screen through [`test_link::Linked::bytes`] (for the
/// ingest entry points) or [`test_link::Linked::screen`] (for `UpbNodeTree::from_screen`). Every
/// screen is linked into one table per process, loaded into `GLOBAL_STYLE_TABLE` before the call
/// returns; ids stay stable as it grows, so screens linked earlier stay valid.
#[cfg(test)]
pub(crate) mod test_link {
    use protobuf::{Parse as _, Serialize as _};
    use std::sync::{Mutex, MutexGuard};

    static LINKER: Mutex<Option<aether_styles::InlineLinker>> = Mutex::new(None);

    /// Keeps `GLOBAL_STYLE_TABLE` this test's while it lives: it holds the native-asset test lock,
    /// which every test that loads a table takes.
    pub(crate) struct Linked {
        _guard: MutexGuard<'static, ()>,
    }

    pub(crate) fn lock() -> Linked {
        Linked {
            _guard: crate::token_resolver::NATIVE_ASSETS_TEST_LOCK
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        }
    }

    impl Linked {
        /// Links the serialized `UIScreen` `screen`, loads the grown table and returns the linked
        /// screen as native clients receive it.
        pub(crate) fn bytes(&self, screen: &[u8]) -> Vec<u8> {
            let mut guard = LINKER.lock().unwrap_or_else(|e| e.into_inner());
            let linker = guard.get_or_insert_with(aether_styles::InlineLinker::new);
            let (linked, findings) = linker.link(screen).expect("test_link: not a UIScreen");
            assert!(findings.is_empty(), "test_link: {findings:?}");
            let table = linker.table().expect("a linked table").clone();
            crate::token_resolver::GLOBAL_STYLE_TABLE
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .load_table(table);
            linked
        }

        /// Loads the serialized `StyleTable` at `path` (the one `route_goldens_native` links the
        /// route goldens into) in place of the process table, until the next [`Self::bytes`].
        pub(crate) fn load_table_file(&self, path: &std::path::Path) {
            let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert!(
                crate::token_resolver::aether_load_style_table_bytes(bytes),
                "{}: not a StyleTable",
                path.display()
            );
        }

        /// [`Self::bytes`] for a `UIScreen` message.
        pub(crate) fn screen(
            &self,
            screen: &layout_rust_proto::UIScreen,
        ) -> layout_rust_proto::UIScreen {
            let linked = self.bytes(&screen.serialize().expect("UIScreen serializes"));
            layout_rust_proto::UIScreen::parse(&linked).expect("linked UIScreen parses")
        }

        /// [`Self::screen`] for a screen whose root is `root`.
        pub(crate) fn root(&self, root: layout_rust_proto::UINode) -> layout_rust_proto::UIScreen {
            let mut screen = layout_rust_proto::UIScreen::new();
            screen.set_root(root);
            self.screen(&screen)
        }
    }
}

#[cfg(feature = "host_resolver")]
pub use host_resolver::{ActiveStudy, HostResolver};
pub use pre_derived_cache::{PreDerivedLayout, PreDerivedLayoutCache};

// Key-value state change representation packet
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "jit_resolver", derive(serde::Serialize, serde::Deserialize))]
pub struct StateChange {
    pub key: String,
    pub value: String,
}

/// What a state-valued expression -- `SetStateParams.value_expr`,
/// `ServerActionParams.optimistic_state` -- writes, already formatted the way
/// the string-keyed store holds values, so no client re-parses a JSON or
/// JavaScript-`toString` rendering of the result.
///
/// `value` is the whole result as one store value: text as-is, numbers and
/// booleans in JavaScript spelling, lists and objects as JSON text, and a null
/// result as `"null"` (which the store reads back as null). When the result is
/// an object, `is_object` is set and `entries` are its fields, sorted by key,
/// each formatted the same way except that a null field is the empty string,
/// as a JSON body's null field is (`entity_arena::flat_object_state_updates`);
/// `optimistic_state` spreads those key by key. An empty or unparseable
/// expression, or an evaluation error, is the default: an empty scalar
/// `value`. See [`AotEngine::evaluate_state_writes`].
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EvaluatedStateWrites {
    pub is_object: bool,
    pub value: String,
    pub entries: Vec<StateChange>,
}

impl EvaluatedStateWrites {
    /// Formats an evaluation result; see the type docs.
    pub fn from_value(value: &ast_evaluator::EvaluatedValue) -> Self {
        use ast_evaluator::EvaluatedValue as V;
        match value {
            V::Object(fields) => {
                let mut entries: Vec<StateChange> = fields
                    .iter()
                    .map(|(key, v)| StateChange { key: key.clone(), value: v.to_state_string() })
                    .collect();
                entries.sort_by(|a, b| a.key.cmp(&b.key));
                Self { is_object: true, value: value.to_state_string(), entries }
            }
            V::Null => Self { is_object: false, value: "null".to_string(), entries: Vec::new() },
            other => Self { is_object: false, value: other.to_state_string(), entries: Vec::new() },
        }
    }

    /// The JNI cursor layout: `bool is_object`, `str value`, `i32 count`, then
    /// `count` (`str key`, `str value`) pairs.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn to_cursor_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        cursor_codec::write_bool(&mut out, self.is_object);
        cursor_codec::write_str(&mut out, self.value.as_bytes());
        cursor_codec::write_i32(&mut out, self.entries.len() as i32);
        for entry in &self.entries {
            cursor_codec::write_str(&mut out, entry.key.as_bytes());
            cursor_codec::write_str(&mut out, entry.value.as_bytes());
        }
        out
    }
}

/// Origin of a state write, used by the route-trust gate to decide whether
/// `_`-prefixed and `env.*` keys are permitted on trusted routes.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Enum)
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum StateWriteSource {
    /// Layout-authored command (`SET_STATE`, `TOGGLE_STATE`, `SERIALIZE_FORM`, etc.).
    LayoutCommand = 0,
    /// Lifecycle or target key of a `SERVER_ACTION` (`loading_key`, `error_key`, `target_key`).
    ServerAction = 1,
    /// Key extracted from a server-action response body (`LayoutResponse.state_delta` or JSON).
    ServerResponse = 2,
}

impl StateWriteSource {
    pub fn from_i32(value: i32) -> Self {
        match value {
            1 => StateWriteSource::ServerAction,
            2 => StateWriteSource::ServerResponse,
            _ => StateWriteSource::LayoutCommand,
        }
    }
}

/// Evaluates `raw_key` against the route-trust write gate.
///
/// * `sys.` and `_aether` keys are the renderer's own bookkeeping: a server response or a server
///   action's error/rollback plumbing may never write them at any trust level, and an untrusted
///   layout command may not either. A trusted layout keeps typed `LAYOUT_COMMAND` access to them.
/// * A server response reaching an untrusted route may only write inside `sandbox.`.
/// * An untrusted route's layout-authored `storage.` / `session.` keys are redirected into
///   `sandbox.`, so navigation away from the route purges them.
pub fn gated_state_key_str(
    raw_key: &str,
    is_trusted: bool,
    source: StateWriteSource,
) -> Option<String> {
    let key = raw_key.strip_prefix("state.").unwrap_or(raw_key);
    if key.is_empty() {
        return None;
    }
    if auth_state::is_read_only_auth_state_key(key)
        || notifications_state::is_read_only_notifications_state_key(key)
        || mcp_apps::is_read_only_mcp_state_key(key)
        || key == "_aether_loc_route"
        || key == "_aether_loc_epoch"
    {
        return None;
    }
    let is_reserved = key == "sys" || key.starts_with("sys.") || key.starts_with("_aether");
    if is_trusted {
        return if is_reserved && source != StateWriteSource::LayoutCommand {
            None
        } else {
            Some(key.to_string())
        };
    }
    if is_reserved {
        return None;
    }
    match source {
        StateWriteSource::ServerResponse => {
            if key.starts_with(aether_common::constants::SECURITY_SANDBOX_PREFIX) {
                Some(key.to_string())
            } else {
                None
            }
        }
        StateWriteSource::LayoutCommand | StateWriteSource::ServerAction => {
            if key.starts_with("storage.") || key.starts_with("session.") {
                Some(format!("{}{}", aether_common::constants::SECURITY_SANDBOX_PREFIX, key))
            } else {
                Some(key.to_string())
            }
        }
    }
}

/// The state key a `StatePatchOperation` targets: its `state_path` (else
/// `path`) with any leading `/` and `state.` prefix stripped.
pub(crate) fn patch_op_state_key(op: &::layout_rust_proto::StatePatchOperationView<'_>) -> String {
    let raw = if !op.state_path().is_empty() {
        op.state_path().to_str().unwrap_or_default()
    } else {
        op.path().to_str().unwrap_or_default()
    };
    let key = raw.trim_start_matches('/');
    key.strip_prefix("state.").unwrap_or(key).to_string()
}

/// JavaScript truthiness of a JSON value, so resource-response field selection
/// (`a || b || c`) matches the web runtime.
fn json_truthy(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Null => false,
        serde_json::Value::Bool(b) => *b,
        serde_json::Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        serde_json::Value::String(s) => !s.is_empty(),
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => true,
    }
}

/// Resolves the state-store key a form control or input bound to `raw_key`
/// reads its value from on a route of trust `is_trusted`.
pub fn control_read_key_str(raw_key: &str, is_trusted: bool) -> String {
    gated_state_key_str(raw_key, is_trusted, StateWriteSource::LayoutCommand)
        .unwrap_or_else(|| raw_key.to_string())
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_gated_state_key(
    raw_key: String,
    is_trusted: bool,
    source: StateWriteSource,
) -> Option<String> {
    let result = gated_state_key_str(&raw_key, is_trusted, source);
    if result.is_none() {
        aether_warn!("StateWriteGate rejected key '{}' from {:?}", raw_key, source);
    }
    result
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_control_read_key(raw_key: String, is_trusted: bool) -> String {
    control_read_key_str(&raw_key, is_trusted)
}

/// Wire-ready HTTP request headers and body prepared by Rust for a `SERVER_ACTION`.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedServerActionRequest {
    pub content_type: String,
    pub accept: String,
    pub body: Vec<u8>,
}

/// Outcome returned after Rust decodes and applies a 2xx server-action HTTP response.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerActionResponseOutcome {
    pub applied_keys: u32,
    pub body_text: String,
    pub effective_target_binding: Option<String>,
}

/// Outcome of a gRPC server-action response (`AetherActionService.SubmitAction`).
///
/// `grpc_status` is the call's gRPC status code (0 = OK). On any other status
/// nothing was applied and the client takes its error path (rollback,
/// `error_state_key` = `grpc_message`, `on_error`).
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionResponseOutcome {
    pub grpc_status: i32,
    /// `grpc-message`, percent-decoded; empty on success.
    pub grpc_message: String,
    pub applied_keys: u32,
    /// `ActionResponse.result` as the state store holds it (strings as-is,
    /// lists and structs as JSON text); empty when unset.
    pub result_text: String,
    pub effective_target_binding: Option<String>,
}

/// Serializes `(key, value)` form fields into a deterministic RFC 8259 JSON object
/// (keys sorted in UTF-16 code-unit order). Used by `SERIALIZE_FORM` and JSON
/// server-action requests.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_form_data_json(fields: Vec<StateChange>) -> String {
    entity_arena::encode_json_string_map(fields.into_iter().map(|c| (c.key, c.value)))
}

/// The canonical error-key message for a non-2xx HTTP response:
/// `HTTP <status> <IANA phrase>`, or `HTTP <status>` for an unregistered code
/// (STATE_SEMANTICS §5, `aether_common::http_errors`).
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_http_error_message(status: i32) -> String {
    aether_common::http_errors::http_error_message(i64::from(status))
}

/// The canonical error-key message for a failure before any HTTP response:
/// `Network error: <kind>`, where `kind` is one of `offline`, `timeout`,
/// `dns`, `tls`, `aborted`; anything else reads `unknown`.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_network_error_message(kind: String) -> String {
    aether_common::http_errors::NetworkErrorKind::from_token(&kind).message()
}

/// Prepares the `Content-Type`, `Accept` and body of a `SERVER_ACTION` request
/// for the transport its `ServerActionParams.mobile_transport` names
/// (`ActionTransport` enum number):
///
/// * `UNSPECIFIED` (0) / `HTTP_JSON` (1): a deterministic JSON object of `params`
///   (`application/json; charset=utf-8`, `Accept: application/json`).
/// * `GRPC` (2): the `AetherActionService.SubmitAction` request, a `FormData` carrying `params`,
///   `action` (the logical URL) and `rollback_id`, in a gRPC length-prefixed frame
///   (`application/grpc+proto` both ways).
///
/// Any other number is an error rather than a silent JSON fallback.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_prepare_server_action_request(
    transport: i32,
    action: String,
    rollback_id: String,
    params: Vec<StateChange>,
) -> Result<PreparedServerActionRequest, AetherError> {
    aether_prepare_server_action_request_with_encoding(transport, 0, action, rollback_id, params)
}

/// Splits NUL-paired `key\0value\0...` bytes into pairs, skipping empty keys.
pub(crate) fn nul_pairs(text: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let mut parts = text.split('\0');
    while let (Some(k), Some(v)) = (parts.next(), parts.next()) {
        if !k.is_empty() {
            pairs.push((k.to_owned(), v.to_owned()));
        }
    }
    pairs
}

/// Writes an `INVOKE_HOST_FUNCTION` command's evaluated `args` (`key` a dotted
/// field path, `value` as the client evaluated it) into its typed `payload` of
/// message type `payload_type` ([`proto_wire::patch_host_payload`]). `None`
/// when the type is unregistered or no arg names one of its fields: pass the
/// payload as authored.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_patch_host_payload(
    payload_type: String,
    payload: Vec<u8>,
    args: Vec<StateChange>,
) -> Option<Vec<u8>> {
    let args: Vec<(String, String)> = args.into_iter().map(|c| (c.key, c.value)).collect();
    proto_wire::patch_host_payload(&payload_type, &payload, &args)
}

/// Registers a serialized `ProtoSchemaTable` ([`proto_schema::load_table_bytes`]).
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_load_proto_schema_table_bytes(bytes: Vec<u8>) -> bool {
    proto_schema::load_table_bytes(&bytes)
}

/// [`aether_prepare_server_action_request`] with the body encoding of an HTTP request named by
/// `enc_type` (`FormEncType` enum number: the action's `ServerActionParams.enc_type`, else the
/// submitting form's or button's `UINode.form_enc_type`), as a browser encodes a form submission:
///
/// * `UNSPECIFIED` (0) / `JSON` (1): the JSON object above.
/// * `URL_ENCODED` (3): `application/x-www-form-urlencoded`, `key=value` pairs joined by `&`.
/// * `MULTIPART` (4): `multipart/form-data`, one `form-data` part per field.
/// * `TEXT_PLAIN` (5): `text/plain`, one `key=value` line per field (CRLF-terminated).
///
/// Fields keep the JSON body's deterministic order (keys sorted). The response is read as JSON
/// whatever the request encoding (`Accept: application/json`). gRPC ignores `enc_type`: its body
/// is always the `FormData` message. An unknown `enc_type` is an error rather than a silent
/// JSON fallback.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_prepare_server_action_request_with_encoding(
    transport: i32,
    enc_type: i32,
    action: String,
    rollback_id: String,
    params: Vec<StateChange>,
) -> Result<PreparedServerActionRequest, AetherError> {
    use layout_proto::ActionTransport;
    if transport == i32::from(ActionTransport::Unspecified)
        || transport == i32::from(ActionTransport::HttpJson)
    {
        let (content_type, body) = encode_form_body(enc_type, params)?;
        Ok(PreparedServerActionRequest {
            content_type,
            accept: entity_arena::SERVER_ACTION_ACCEPT.to_string(),
            body,
        })
    } else if transport == i32::from(ActionTransport::Grpc) {
        let message = entity_arena::encode_form_data_proto(
            &action,
            &rollback_id,
            params.into_iter().map(|c| (c.key, c.value)),
        )
        .map_err(|details| AetherError::ParseError { details })?;
        let body = entity_arena::encode_grpc_frame(&message)
            .map_err(|details| AetherError::ParseError { details })?;
        Ok(PreparedServerActionRequest {
            content_type: entity_arena::GRPC_CONTENT_TYPE.to_string(),
            accept: entity_arena::GRPC_CONTENT_TYPE.to_string(),
            body,
        })
    } else {
        Err(AetherError::ParseError {
            details: format!("unknown server-action transport {transport}"),
        })
    }
}

/// The boundary of a `multipart/form-data` server-action body. Fixed (the body is deterministic,
/// like the JSON one) and long and unusual enough not to occur in a field; a field that contains
/// it anyway is rejected rather than sent corrupted.
pub(crate) const MULTIPART_FORM_BOUNDARY: &str = "----AetherFormBoundary7MA4YWxkTrZu0gW";

/// `(Content-Type, body)` of a form submission's `params` under `enc_type` (`FormEncType`
/// number); see [`aether_prepare_server_action_request_with_encoding`].
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn encode_form_body(
    enc_type: i32,
    params: Vec<StateChange>,
) -> Result<(String, Vec<u8>), AetherError> {
    use layout_proto::FormEncType;
    let mut fields: Vec<(String, String)> = params.into_iter().map(|c| (c.key, c.value)).collect();
    // The JSON body's order: keys in UTF-16 code-unit order, so every encoding is deterministic.
    fields.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
    if enc_type == i32::from(FormEncType::Unspecified) || enc_type == i32::from(FormEncType::Json) {
        return Ok((
            entity_arena::SERVER_ACTION_JSON_REQUEST_CONTENT_TYPE.to_string(),
            entity_arena::encode_json_string_map(fields).into_bytes(),
        ));
    }
    if enc_type == i32::from(FormEncType::UrlEncoded) {
        // WHATWG `application/x-www-form-urlencoded` serializer: unreserved bytes as is, space as
        // `+`, every other byte percent-encoded.
        fn encode(s: &str, out: &mut String) {
            for b in s.bytes() {
                match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                        out.push(b as char)
                    }
                    b' ' => out.push('+'),
                    _ => out.push_str(&format!("%{b:02X}")),
                }
            }
        }
        let mut body = String::new();
        for (i, (k, v)) in fields.iter().enumerate() {
            if i > 0 {
                body.push('&');
            }
            encode(k, &mut body);
            body.push('=');
            encode(v, &mut body);
        }
        return Ok((
            "application/x-www-form-urlencoded; charset=utf-8".to_string(),
            body.into_bytes(),
        ));
    }
    if enc_type == i32::from(FormEncType::Multipart) {
        let mut body = String::new();
        for (k, v) in &fields {
            if k.contains(MULTIPART_FORM_BOUNDARY) || v.contains(MULTIPART_FORM_BOUNDARY) {
                return Err(AetherError::ParseError {
                    details: "a form field contains the multipart boundary".to_string(),
                });
            }
            // HTML's `multipart/form-data` name escaping: `"` and line breaks percent-encoded.
            let name = k.replace('"', "%22").replace('\r', "%0D").replace('\n', "%0A");
            body.push_str("--");
            body.push_str(MULTIPART_FORM_BOUNDARY);
            body.push_str("\r\nContent-Disposition: form-data; name=\"");
            body.push_str(&name);
            body.push_str("\"\r\n\r\n");
            body.push_str(v);
            body.push_str("\r\n");
        }
        body.push_str("--");
        body.push_str(MULTIPART_FORM_BOUNDARY);
        body.push_str("--\r\n");
        return Ok((
            format!("multipart/form-data; boundary={MULTIPART_FORM_BOUNDARY}"),
            body.into_bytes(),
        ));
    }
    if enc_type == i32::from(FormEncType::TextPlain) {
        let mut body = String::new();
        for (k, v) in &fields {
            body.push_str(k);
            body.push('=');
            body.push_str(v);
            body.push_str("\r\n");
        }
        return Ok(("text/plain; charset=utf-8".to_string(), body.into_bytes()));
    }
    Err(AetherError::ParseError { details: format!("unknown form encoding {enc_type}") })
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "jit_resolver", derive(serde::Serialize, serde::Deserialize))]
pub struct AetherTemplateSyncItem {
    pub template_id: String,
    pub template_url: String,
    pub css_url: String,
    pub version: String,
    pub priority: i32,
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "jit_resolver", derive(serde::Serialize, serde::Deserialize))]
pub struct PrefetchTemplatePayload {
    pub template_id: String,
    pub template_url: String,
    pub template_bytes: Vec<u8>,
    pub css_url: String,
    pub css_content: String,
}

pub trait StateChangeListener: Send + Sync {
    fn on_state_changed(&self, key: &str, value: &str);

    /// Identity of the host sink behind this listener, when it was registered
    /// through `StateStore::register_change_sink`; 0 for every other listener.
    fn sink_token(&self) -> u64 {
        0
    }
}

/// Host-side sink for committed state changes, the FFI-facing twin of
/// `StateChangeListener` (whose `&str` signature is not expressible over
/// UniFFI). Android reaches the same wakeup through the JNI bridge
/// (`jni_bridge.rs`); this is how the iOS canvas learns that a typed command,
/// a server-action response or a plugin wrote the store, without anyone having
/// to remember to post a notification afterwards.
///
/// Called synchronously on the writing thread with no store lock held, once
/// per committed change (or once per change when a batch commits). The sink
/// must return quickly and must not assume the main thread.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export(callback_interface)
)]
pub trait StateChangeSink: Send + Sync {
    fn on_state_changed(&self, key: String, value: String);
}

/// Adapts a host `StateChangeSink` to the internal listener list.
struct SinkListener {
    sink: Box<dyn StateChangeSink>,
    token: u64,
}

impl StateChangeListener for SinkListener {
    fn on_state_changed(&self, key: &str, value: &str) {
        self.sink.on_state_changed(key.to_string(), value.to_string());
    }

    fn sink_token(&self) -> u64 {
        self.token
    }
}

static NEXT_SINK_TOKEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Error)
)]
#[derive(Debug, Clone)]
pub enum StorageError {
    Failed { details: String },
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StorageError::Failed { details } => write!(f, "Storage operation failed: {}", details),
        }
    }
}

impl std::error::Error for StorageError {}

/// Platform-agnostic Namespaced Binary Key-Value Storage Provider.
/// Delegated to the host application's native storage engine (e.g. Android System SQLite).
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export(callback_interface)
)]
pub trait AetherStorageProvider: Send + Sync + std::fmt::Debug {
    /// Reads a binary payload from the persistent store.
    fn get_item(&self, namespace: String, key: String) -> Result<Option<Vec<u8>>, StorageError>;

    /// Writes a binary payload to the persistent store with an optional Time-To-Live (TTL).
    /// A ttl_secs of -1 indicates no expiration.
    fn set_item(
        &self,
        namespace: String,
        key: String,
        value: Vec<u8>,
        ttl_secs: i32,
    ) -> Result<(), StorageError>;

    /// Removes a specific key from the persistent store.
    fn remove_item(&self, namespace: String, key: String) -> Result<(), StorageError>;

    /// Clears all keys belonging to a specific namespace.
    fn clear_namespace(&self, namespace: String) -> Result<(), StorageError>;
}

/// FFI-facing record of number-formatting options passed to
/// [`AetherLocaleFormatter::format_number`].
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NumberFormatOptions {
    pub style: Option<String>,
    pub currency: Option<String>,
    pub currency_display: Option<String>,
    pub unit: Option<String>,
    pub unit_display: Option<String>,
    pub notation: Option<String>,
    pub compact_display: Option<String>,
    pub sign_display: Option<String>,
    pub use_grouping: Option<bool>,
    pub minimum_integer_digits: Option<i32>,
    pub minimum_fraction_digits: Option<i32>,
    pub maximum_fraction_digits: Option<i32>,
    pub minimum_significant_digits: Option<i32>,
    pub maximum_significant_digits: Option<i32>,
    pub locale: Option<String>,
}

impl From<aether_common::number_format::NumberFormatOptions> for NumberFormatOptions {
    fn from(o: aether_common::number_format::NumberFormatOptions) -> Self {
        Self {
            style: o.style,
            currency: o.currency,
            currency_display: o.currency_display,
            unit: o.unit,
            unit_display: o.unit_display,
            notation: o.notation,
            compact_display: o.compact_display,
            sign_display: o.sign_display,
            use_grouping: o.use_grouping,
            minimum_integer_digits: o.minimum_integer_digits,
            minimum_fraction_digits: o.minimum_fraction_digits,
            maximum_fraction_digits: o.maximum_fraction_digits,
            minimum_significant_digits: o.minimum_significant_digits,
            maximum_significant_digits: o.maximum_significant_digits,
            locale: o.locale,
        }
    }
}

impl From<NumberFormatOptions> for aether_common::number_format::NumberFormatOptions {
    fn from(o: NumberFormatOptions) -> Self {
        Self {
            style: o.style,
            currency: o.currency,
            currency_display: o.currency_display,
            unit: o.unit,
            unit_display: o.unit_display,
            notation: o.notation,
            compact_display: o.compact_display,
            sign_display: o.sign_display,
            use_grouping: o.use_grouping,
            minimum_integer_digits: o.minimum_integer_digits,
            minimum_fraction_digits: o.minimum_fraction_digits,
            maximum_fraction_digits: o.maximum_fraction_digits,
            minimum_significant_digits: o.minimum_significant_digits,
            maximum_significant_digits: o.maximum_significant_digits,
            locale: o.locale,
        }
    }
}

/// FFI-facing record of date-time-formatting options passed to
/// [`AetherLocaleFormatter::format_date_time`].
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DateTimeFormatOptions {
    pub preset: Option<String>,
    pub date_style: Option<String>,
    pub time_style: Option<String>,
    pub year: Option<String>,
    pub month: Option<String>,
    pub day: Option<String>,
    pub weekday: Option<String>,
    pub hour: Option<String>,
    pub minute: Option<String>,
    pub second: Option<String>,
    pub hour12: Option<bool>,
    pub time_zone: Option<String>,
    pub locale: Option<String>,
}

impl From<aether_common::number_format::DateTimeFormatOptions> for DateTimeFormatOptions {
    fn from(o: aether_common::number_format::DateTimeFormatOptions) -> Self {
        Self {
            preset: o.preset,
            date_style: o.date_style,
            time_style: o.time_style,
            year: o.year,
            month: o.month,
            day: o.day,
            weekday: o.weekday,
            hour: o.hour,
            minute: o.minute,
            second: o.second,
            hour12: o.hour12,
            time_zone: o.time_zone,
            locale: o.locale,
        }
    }
}

impl From<DateTimeFormatOptions> for aether_common::number_format::DateTimeFormatOptions {
    fn from(o: DateTimeFormatOptions) -> Self {
        Self {
            preset: o.preset,
            date_style: o.date_style,
            time_style: o.time_style,
            year: o.year,
            month: o.month,
            day: o.day,
            weekday: o.weekday,
            hour: o.hour,
            minute: o.minute,
            second: o.second,
            hour12: o.hour12,
            time_zone: o.time_zone,
            locale: o.locale,
        }
    }
}

/// FFI-facing record of relative-time options passed to
/// [`AetherLocaleFormatter::format_relative_time`] (`Intl.RelativeTimeFormat`).
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelativeTimeFormatOptions {
    /// `"always"` (default) or `"auto"`.
    pub numeric: Option<String>,
    /// `"long"` (default), `"short"` or `"narrow"`.
    pub style: Option<String>,
    pub locale: Option<String>,
}

impl From<aether_common::relative_list_format::RelativeTimeFormatOptions>
    for RelativeTimeFormatOptions
{
    fn from(o: aether_common::relative_list_format::RelativeTimeFormatOptions) -> Self {
        Self { numeric: o.numeric, style: o.style, locale: o.locale }
    }
}

impl From<RelativeTimeFormatOptions>
    for aether_common::relative_list_format::RelativeTimeFormatOptions
{
    fn from(o: RelativeTimeFormatOptions) -> Self {
        Self { numeric: o.numeric, style: o.style, locale: o.locale }
    }
}

/// FFI-facing record of list options passed to
/// [`AetherLocaleFormatter::format_list`] (`Intl.ListFormat`).
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListFormatOptions {
    /// `"conjunction"` (default), `"disjunction"` or `"unit"`.
    pub list_type: Option<String>,
    /// `"long"` (default), `"short"` or `"narrow"`.
    pub style: Option<String>,
    pub locale: Option<String>,
}

impl From<aether_common::relative_list_format::ListFormatOptions> for ListFormatOptions {
    fn from(o: aether_common::relative_list_format::ListFormatOptions) -> Self {
        Self { list_type: o.list_type, style: o.style, locale: o.locale }
    }
}

impl From<ListFormatOptions> for aether_common::relative_list_format::ListFormatOptions {
    fn from(o: ListFormatOptions) -> Self {
        Self { list_type: o.list_type, style: o.style, locale: o.locale }
    }
}

/// Host-delegated CLDR number and date-time formatter (Foundation on Apple platforms,
/// `android.icu` on Android). When no host formatter is installed, `core` falls back
/// to the deterministic pure-Rust `en-US` implementation in `aether_common::number_format`.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export(callback_interface)
)]
pub trait AetherLocaleFormatter: Send + Sync + std::fmt::Debug {
    /// Returns the host's current BCP-47 formatting locale (e.g. `"en-US"`, `"de-DE"`).
    fn current_locale(&self) -> String;

    /// Formats `value` according to `options` (`options.locale` is pre-populated by `core`
    /// with the explicit locale override or `sys.deviceLocale`).
    fn format_number(&self, value: f64, options: NumberFormatOptions) -> String;

    /// Formats `epoch_ms` according to `options` (`options.locale` is pre-populated by `core`
    /// with the explicit locale override or `sys.deviceLocale`).
    fn format_date_time(&self, epoch_ms: f64, options: DateTimeFormatOptions) -> String;

    /// Formats `value` `unit`s from now (`unit` is a singular `Intl.RelativeTimeFormat`
    /// unit: `year`, `quarter`, `month`, `week`, `day`, `hour`, `minute`, `second`).
    /// `value` is always finite. An empty result falls back to the `en-US` formatter.
    fn format_relative_time(
        &self,
        value: f64,
        unit: String,
        options: RelativeTimeFormatOptions,
    ) -> String;

    /// Joins `items` into a locale list (`"a, b, and c"`). An empty result for a
    /// non-empty list falls back to the `en-US` formatter.
    fn format_list(&self, items: Vec<String>, options: ListFormatOptions) -> String;
}

/// Locking that survives a poisoned mutex.
///
/// `Mutex::lock().unwrap()` is a panic site, and a peculiarly nasty one: a
/// mutex is poisoned only when some *other* thread panicked while holding it,
/// so unwrapping here converts one failure into a panic on every thread that
/// subsequently touches the same lock. On a UI runtime that means a single
/// unlucky frame takes down state, layout, and routing together.
///
/// Recovering is sound for the way these locks are used. They guard plain data
/// -- maps, vectors of listeners, cached ids -- not multi-step invariants that
/// a half-finished write would corrupt. A caller that observes a slightly
/// stale value renders one bad frame; a caller that panics kills the app.
///
/// This also keeps the lock behavior identical under both panic strategies.
/// Under `-Cpanic=abort` poisoning cannot happen at all (there is no unwind to
/// set the flag), so `unwrap()` there is dead code that merely looks like a
/// safety check.
pub(crate) trait LockRecover<T: ?Sized> {
    /// Acquires the lock, taking the guard even if the mutex was poisoned.
    fn lock_recover(&self) -> std::sync::MutexGuard<'_, T>;
}

impl<T: ?Sized> LockRecover<T> for Mutex<T> {
    fn lock_recover(&self) -> std::sync::MutexGuard<'_, T> {
        self.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// `LockRecover` for reader-writer locks; same rationale.
pub(crate) trait RwLockRecover<T: ?Sized> {
    fn read_recover(&self) -> std::sync::RwLockReadGuard<'_, T>;
    fn write_recover(&self) -> std::sync::RwLockWriteGuard<'_, T>;
}

impl<T: ?Sized> RwLockRecover<T> for std::sync::RwLock<T> {
    fn read_recover(&self) -> std::sync::RwLockReadGuard<'_, T> {
        self.read().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn write_recover(&self) -> std::sync::RwLockWriteGuard<'_, T> {
        self.write().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Incremental list-mutation hint recorded by `StateStore::append_evaluated_state`
/// and `PATCH_OP_ADD` operations so `upb_parser::plan_repeater_update` can skip
/// $O(N)$ prefix hashing and mount only the newly appended slice in $O(\text{page})$ time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListDelta {
    /// `count` items were appended starting at `start_index` (the list length before append).
    Appended { start_index: usize, count: usize },
}

/// Prefix used for lightweight version tokens stored in `StateStore.values` when a
/// structured `EvaluatedValue` (`Array` or `Object`) is written via `set_evaluated_state`
/// or `append_evaluated_state`. `get_state` lazily serializes the underlying
/// `EvaluatedValue` to JSON only if a string caller explicitly requests it.
pub const EVAL_VERSION_TOKEN_PREFIX: &str = "\x00__aether_eval_v";

pub mod auth_state;
pub mod layout_cache;
pub mod node_attrs;
pub mod notifications_state;
pub mod router_and_aot;
pub(crate) mod server_commands;
pub mod state_store;
pub mod state_store_eval;
pub mod viewport_state;
pub mod viewport_updates;

pub use auth_state::*;
pub use layout_cache::*;
pub use node_attrs::*;
pub use notifications_state::*;
pub use router_and_aot::*;
pub use state_store::*;
pub use viewport_state::*;

#[allow(unused_imports)]
pub(crate) use layout_cache::content_fingerprint;
#[allow(unused_imports)]
pub(crate) use state_store::class_override_key;
#[allow(unused_imports)]
pub(crate) use viewport_state::{
    repeater_instance_suffix, DirtyPhases, DIRTY_PHASES_CAP, NEXT_CANVAS_SCOPE,
};

#[cfg(test)]
#[path = "structured_state_bench.rs"]
mod structured_state_bench;
#[cfg(test)]
mod tests;

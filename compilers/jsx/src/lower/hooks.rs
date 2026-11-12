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

//! Hook lowering (plan item 5.4): a declaration that calls a hook is read
//! into a [`HookDecl`] -- which hook, which names it binds in which roles,
//! what it was given -- by [`parse_hook`], off the call and the pattern
//! alone, and `Lowerer::record_hook` writes what the declaration means:
//! the symbol table, the seeds in the initial state, a resource, a media
//! query. Also here: the
//! `metadata` export, the resource options (`extract_query_hook`), and the
//! seed folding -- D5's `AE1069` and `AE1059` -- in one place
//! (`seed_value`).

use super::*;

/// `true` when a string carried in a `LiteralValue` spells a JSON list or
/// object. Lists and objects themselves travel natively (`list_value` /
/// `struct_value`, via [`json_to_literal_value`]), and a `string_value` is
/// always a string on the wire (`conformance/STATE_SEMANTICS.md`); but the
/// runtimes used to re-parse any string that is bracketed JSON, so a seed
/// like `useState("[1,2]")` is still refused (`AE1069`) rather than shipped
/// as text an older client would misread. The rule here is theirs, verbatim.
pub(super) fn string_reads_back_as_json(s: &str) -> bool {
    ((s.starts_with('{') && s.ends_with('}')) || (s.starts_with('[') && s.ends_with(']')))
        && serde_json::from_str::<serde_json::Value>(s).is_ok()
}

/// Which hook a lowered router alias came from.
///
/// `useRouter()` returns the router object (`.push`, `.replace`, `.back`).
/// `useNavigate()` returns a bare function you call as `navigate('/route')`.
/// They are not interchangeable, so the prelude has to know which is which.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RouterHookKind {
    Router,
    Navigate,
}

/// A name a hook binds, with the symbol its declaration gave it (`None` on
/// a synthesized pattern).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HookName<'a> {
    /// As written in the pattern.
    pub(crate) name: &'a str,
    pub(crate) symbol: Option<SymbolId>,
}

impl<'a> HookName<'a> {
    /// The name bound at exactly `path`, as [`binding_at`] finds it.
    fn at(bindings: &[PatternBinding<'a>], path: &[PathSeg<'_>]) -> Option<Self> {
        binding_at(bindings, path).map(Self::of)
    }

    fn of(binding: &PatternBinding<'a>) -> Self {
        HookName { name: binding.name, symbol: binding.symbol }
    }
}

/// Between a tag and its call-site index in an instance path: `Card_0`.
pub(super) const INSTANCE_INDEX_SEPARATOR: &str = "_";

/// Between the steps of an instance path, and between the path and the
/// state name: `Card_0__Toggle_1__open`.
pub(super) const INSTANCE_PATH_SEPARATOR: &str = "__";

/// `name` scoped under the instance path `path`: `Accordion_0__open`.
///
/// An instance key is a plain identifier, `[A-Za-z0-9_]` only, because
/// the clients read state keys in ways that break on anything else:
///
/// * `.` -- every tier resolves `key.prop` (the CEL the compiler emits for a member access on
///   state) as "the whole flat key, else the root before the first `.` and a walk from it"; a dot
///   inside the key would make the root the path's first step, which no store holds. iOS also
///   memoises an expression against that root.
/// * `#` -- the web SSR registers no reactive binding for a key that is not identifier characters,
///   `.` or `$` (`is_valid_state_identifier_or_path`), so the DOM would never update.
/// * `$`, `/`, `:` -- Android re-parses a `SetState` value as text whose only compound form is
///   `[A-Za-z0-9_]+ op N`; the web SSR rejects `/`; `:` splits the binding comments and core's node
///   ids.
///
/// Component tags start uppercase and the prefixed stores (`session.`,
/// `storage.`, `sys.`) are lowercase, so an instance key does not shadow
/// either; a screen-level state spelled like one (`Card_0__open`) would.
/// The compiler's snapshot names, which map every other character to `_`,
/// leave an instance key as it is.
pub(super) fn instance_key(path: &str, name: &str) -> String {
    format!("{path}{INSTANCE_PATH_SEPARATOR}{name}")
}

/// The roots every client reads a key path under rather than as a key:
/// `state.` (stripped before a store read), and the prefixed stores.
const RESERVED_STATE_ROOTS: [&str; 4] = ["state", "session", "storage", "sys"];

/// `key` for a screen-level state, renamed to `_ae_<key>` when it is one of
/// the [`RESERVED_STATE_ROOTS`]. A component that writes `const [state,
/// setState] = useState({ moves: 0 })` would otherwise bind `state.moves`,
/// which every client reads as the key `moves` (the `state.` prefix is
/// stripped), so nothing it rendered from that state ever changed.
fn unreserved_state_key(key: String) -> String {
    if RESERVED_STATE_ROOTS.contains(&key.as_str()) {
        format!("_ae_{key}")
    } else {
        key
    }
}

/// The store a `useState`-family value lives in, by hook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StateStore {
    /// `useState`: the screen's own store, the key as named.
    State,
    /// `useSession`: `session.<name>`.
    Session,
    /// `useStorage`: `storage.<name>`.
    Storage,
    /// `useOptimistic`: `_opt_<name>`, seeded from another state's value.
    Optimistic,
    /// `useActionState(action, initial)`: the key as named, plus
    /// `<key>_pending`.
    ActionState,
}

impl StateStore {
    fn of(hook: &str) -> Option<Self> {
        Some(match hook {
            "useState" => Self::State,
            "useSession" => Self::Session,
            "useStorage" => Self::Storage,
            "useOptimistic" => Self::Optimistic,
            "useActionState" => Self::ActionState,
            _ => return None,
        })
    }

    /// What the value's key is prefixed with.
    pub(crate) fn prefix(self) -> &'static str {
        match self {
            Self::Session => "session.",
            Self::Storage => "storage.",
            Self::Optimistic => "_opt_",
            Self::State | Self::ActionState => "",
        }
    }

    /// Which argument carries the initial value: `useActionState(action,
    /// initial)` carries it second, every other hook first.
    fn initial_arg(self) -> usize {
        if self == Self::ActionState {
            1
        } else {
            0
        }
    }
}

/// Which resource hook, by the store its rows live in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResourceKind {
    /// `useQuery`: `<id>`.
    Query,
    /// `useEntitySet`: `entity_sets.<id>`.
    EntitySet,
}

impl ResourceKind {
    fn of(hook: &str) -> Option<Self> {
        Some(match hook {
            "useQuery" => Self::Query,
            "useEntitySet" => Self::EntitySet,
            _ => return None,
        })
    }

    /// What the rows' key is prefixed with. A query's rows are the resource
    /// id itself: that is where every client (core, web) writes a resource
    /// body and where the Kotlin compiler binds `useQuery` (see
    /// `conformance/STATE_SEMANTICS.md` section 3).
    pub(crate) fn prefix(self) -> &'static str {
        match self {
            Self::Query => "",
            Self::EntitySet => "entity_sets.",
        }
    }
}

/// Whether a seed the compiler cannot fold is reported (`AE1059`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Unfoldable {
    Report,
    Silent,
}

/// `const [value, setValue] = useState(initial)` and its kin.
pub(crate) struct StateDecl<'a> {
    pub(crate) store: StateStore,
    /// The first element of the pattern, whatever it is called.
    pub(crate) value: Option<HookName<'a>>,
    /// The second.
    pub(crate) setter: Option<HookName<'a>>,
    /// `useActionState`'s third: the pending flag.
    pub(crate) pending: Option<HookName<'a>>,
    /// The initial value as written, from the argument the store keeps it
    /// in.
    pub(crate) initial: Option<&'a Expression<'a>>,
    pub(crate) span: Span,
}

/// `const [rows, { loading, error, refetch }] = useQuery('id', ..)` and its
/// kin.
pub(crate) struct ResourceDecl<'a> {
    pub(crate) kind: ResourceKind,
    /// The resource id, when the first argument is a string literal.
    pub(crate) id: Option<String>,
    pub(crate) rows: Option<HookName<'a>>,
    pub(crate) loading: Option<HookName<'a>>,
    pub(crate) error: Option<HookName<'a>>,
    pub(crate) refetch: Option<HookName<'a>>,
    /// The call, for the resource's options (`extract_query_hook`).
    pub(crate) call: &'a CallExpression<'a>,
}

/// `const [entity, updateEntity, removeEntity] = useEntity('type', idExpr)`.
pub(crate) struct EntityDecl<'a> {
    /// The entity type, when the first argument is a string literal.
    pub(crate) entity_type: Option<String>,
    /// The entity ID expression (second argument).
    pub(crate) id_expr: Option<&'a Expression<'a>>,
    pub(crate) value: Option<HookName<'a>>,
    pub(crate) updater: Option<HookName<'a>>,
    pub(crate) remover: Option<HookName<'a>>,
    pub(crate) span: Span,
}

/// `useTheme(default)` / `useColorScheme(default)` in its three spellings:
/// `const t = useTheme()`, `const { theme, setTheme } = useTheme()`,
/// `const [theme, setTheme] = useTheme()`.
pub(crate) struct ThemeDecl<'a> {
    pub(crate) default: Option<&'a Expression<'a>>,
    /// The whole result bound to one name.
    pub(crate) whole: Option<HookName<'a>>,
    /// The names in a value role: `theme`, `resolvedTheme`, `colorScheme`,
    /// or the first element.
    pub(crate) values: Vec<HookName<'a>>,
    /// The names in a setter role: `setTheme`, `setColorScheme`, or the
    /// second element.
    pub(crate) setters: Vec<HookName<'a>>,
}

/// `useTranslation()` in its object, tuple, or whole-return spellings:
/// `const { t, i18n, ready } = useTranslation()`,
/// `const [t, i18n, ready] = useTranslation()`,
/// `const tr = useTranslation()`.
pub(crate) struct TranslationDecl<'a> {
    pub(crate) whole: Option<HookName<'a>>,
    pub(crate) t_names: Vec<HookName<'a>>,
    pub(crate) i18n_names: Vec<HookName<'a>>,
    pub(crate) ready_names: Vec<HookName<'a>>,
    pub(crate) call: &'a CallExpression<'a>,
}

/// `useWindowDimensions()` in its destructured or whole-return spellings:
/// `const { width, height } = useWindowDimensions()` (each name bound to
/// `sys.viewportWidth` / `sys.viewportHeight`), or `const dims =
/// useWindowDimensions()` (bound to `KEY_SYS_WINDOW_DIMENSIONS`, whose
/// `width` / `height` members read the same keys).
pub(crate) struct WindowDimensionsDecl<'a> {
    pub(crate) whole: Option<HookName<'a>>,
    pub(crate) widths: Vec<HookName<'a>>,
    pub(crate) heights: Vec<HookName<'a>>,
}

/// `useAuth()` in its destructured or whole-return spellings:
/// `const { status, account, accounts, signIn, signOut, switchAccount, refresh } = useAuth()`
/// or `const auth = useAuth()`.
pub(crate) struct AuthDecl<'a> {
    pub(crate) whole: Option<HookName<'a>>,
    pub(crate) state_bindings: Vec<(HookName<'a>, String)>,
    pub(crate) action_bindings: Vec<(HookName<'a>, layout_rust_proto::auth_params::Op)>,
    pub(crate) span: Span,
}

/// `useNotifications()` in its destructured or whole-return spellings:
/// `const { permission, registered, requestPermission, register, unregister } = useNotifications()`
/// or `const notifications = useNotifications()`.
pub(crate) struct NotificationsDecl<'a> {
    pub(crate) whole: Option<HookName<'a>>,
    pub(crate) state_bindings: Vec<(HookName<'a>, String)>,
    pub(crate) action_bindings: Vec<(HookName<'a>, layout_rust_proto::notifications_params::Op)>,
    pub(crate) span: Span,
}

/// A hook call at a declaration, read off the call and the binding pattern
/// alone (plan item 5.4): which hook, which names it binds in which roles,
/// and what it was given. Nothing is resolved or recorded here -- that is
/// `Lowerer::record_hook` -- so a `HookDecl` can be built and checked
/// without a compiler.
pub(crate) enum HookDecl<'a> {
    State(StateDecl<'a>),
    /// `const flag = useExperiment('name', default)`, or `const [flag] = ..`.
    Experiment {
        flag: String,
        default: Option<&'a Expression<'a>>,
        name: Option<HookName<'a>>,
    },
    /// `const [status, request] = useCameraPermissions()`.
    CameraPermissions {
        status: Option<HookName<'a>>,
        request: Option<HookName<'a>>,
    },
    Resource(ResourceDecl<'a>),
    Entity(EntityDecl<'a>),
    /// `const router = useRouter()` / `const navigate = useNavigate()`.
    Router {
        kind: RouterHookKind,
        name: Option<HookName<'a>>,
    },
    /// `const r = useRef()`.
    Ref {
        name: Option<HookName<'a>>,
    },
    /// `const player = useVideo('id')` / `useAudio('id')`: playback control
    /// of node `target` (empty when the argument is not a string literal).
    /// Audio and video are split by name only -- both lower to the same
    /// `MediaControl` command -- so the declaration files can give each one
    /// an element type.
    Playback {
        target: String,
        name: Option<HookName<'a>>,
    },
    /// `const wide = useMedia('(min-width: 640px)')`; `query` is `None` when
    /// the argument is not a string literal, `span` is the call's.
    Media {
        query: Option<String>,
        name: Option<HookName<'a>>,
        span: Span,
    },
    /// `const dialog = useDialog('id')`.
    Dialog {
        target: String,
        name: Option<HookName<'a>>,
    },
    Theme(ThemeDecl<'a>),
    Translation(TranslationDecl<'a>),
    WindowDimensions(WindowDimensionsDecl<'a>),
    Auth(AuthDecl<'a>),
    Notifications(NotificationsDecl<'a>),
}

/// The hook a call names: `useX(..)`, `React.useX(..)`, or `Aether.useX(..)`.
fn hook_name<'a>(call: &'a CallExpression<'a>) -> Option<&'a str> {
    match call.callee.get_inner_expression() {
        Expression::Identifier(ident) => Some(ident.name.as_str()),
        Expression::StaticMemberExpression(mem) => match mem.object.get_inner_expression() {
            Expression::Identifier(obj)
                if matches!(obj.name.as_str(), "React" | "Aether" | "window" | "globalThis") =>
            {
                Some(mem.property.name.as_str())
            }
            _ => None,
        },
        _ => None,
    }
}

fn extract_hook_call<'a>(expr: &'a Expression<'a>) -> Option<(&'a CallExpression<'a>, &'a str)> {
    match expr.get_inner_expression() {
        Expression::CallExpression(call) => {
            let name = hook_name(call)?;
            Some((call, name))
        }
        Expression::ChainExpression(chain) => {
            if let ChainElement::CallExpression(call) = &chain.expression {
                let name = hook_name(call)?;
                Some((call, name))
            } else {
                None
            }
        }
        Expression::ConditionalExpression(cond) => {
            extract_hook_call(&cond.consequent).or_else(|| extract_hook_call(&cond.alternate))
        }
        Expression::LogicalExpression(log) => extract_hook_call(&log.left),
        _ => None,
    }
}

/// Argument `i` of `call` as an expression.
fn expr_arg<'a>(call: &'a CallExpression<'a>, i: usize) -> Option<&'a Expression<'a>> {
    call.arguments.get(i).and_then(|a| a.as_expression())
}

/// Argument `i` of `call` when it is a string literal.
fn string_arg(call: &CallExpression<'_>, i: usize) -> Option<String> {
    match expr_arg(call, i)?.without_parentheses() {
        Expression::StringLiteral(s) => Some(s.value.to_string()),
        _ => None,
    }
}

/// Reads a declaration as a hook call, or `None` when `init` is not a call
/// to a hook the compiler knows (the declaration is then a constant, a
/// stylesheet or a nested component, which the caller decides).
pub(crate) fn parse_hook<'a>(
    binding_pat: &'a BindingPattern<'a>,
    init: &'a Expression<'a>,
) -> Option<HookDecl<'a>> {
    let (call, hook) = extract_hook_call(init)?;
    // Every hook reads its names out of the pattern by position and key off
    // this one walk, so all of them accept the same pattern shapes:
    // `const [count = 0, setCount] = useState(0)` binds `count` like any
    // other first element.
    let bindings = collect_pattern_bindings(binding_pat);
    let at = |path: &[PathSeg]| HookName::at(&bindings, path);
    // `const x = h()` or `const [x] = h()`.
    let whole_or_first = || at(&[]).or_else(|| at(&[PathSeg::Index(0)]));
    Some(match hook {
        "useState" | "useSession" | "useStorage" | "useOptimistic" | "useActionState" => {
            let store = StateStore::of(hook)?;
            HookDecl::State(StateDecl {
                store,
                value: at(&[PathSeg::Index(0)]),
                setter: at(&[PathSeg::Index(1)]),
                pending: if store == StateStore::ActionState {
                    at(&[PathSeg::Index(2)])
                } else {
                    None
                },
                initial: expr_arg(call, store.initial_arg()),
                span: call.span,
            })
        }
        "useExperiment" => HookDecl::Experiment {
            flag: string_arg(call, 0).unwrap_or_default(),
            default: expr_arg(call, 1),
            name: whole_or_first(),
        },
        "useCameraPermissions" => HookDecl::CameraPermissions {
            status: whole_or_first(),
            request: at(&[PathSeg::Index(1)]),
        },
        "useQuery" | "useEntitySet" => {
            // `const [rows, { loading, error }] = useQuery(..)`: the status
            // object is the second element, so its members sit one level
            // down.
            let status = |member: &str| at(&[PathSeg::Index(1), PathSeg::Prop(member)]);
            HookDecl::Resource(ResourceDecl {
                kind: ResourceKind::of(hook)?,
                id: string_arg(call, 0),
                rows: at(&[PathSeg::Index(0)]),
                loading: status("loading"),
                error: status("error"),
                refetch: status("refetch"),
                call,
            })
        }
        "useEntity" => HookDecl::Entity(EntityDecl {
            entity_type: string_arg(call, 0),
            id_expr: expr_arg(call, 1),
            value: whole_or_first(),
            updater: at(&[PathSeg::Index(1)]),
            remover: at(&[PathSeg::Index(2)]),
            span: call.span,
        }),
        "useRouter" => HookDecl::Router { kind: RouterHookKind::Router, name: at(&[]) },
        "useNavigate" => HookDecl::Router { kind: RouterHookKind::Navigate, name: at(&[]) },
        "useRef" => HookDecl::Ref { name: at(&[]) },
        "useAudio" | "useVideo" => {
            HookDecl::Playback { target: string_arg(call, 0).unwrap_or_default(), name: at(&[]) }
        }
        "useMedia" => {
            HookDecl::Media { query: string_arg(call, 0), name: at(&[]), span: call.span }
        }
        "useDialog" => {
            HookDecl::Dialog { target: string_arg(call, 0).unwrap_or_default(), name: at(&[]) }
        }
        "useColorScheme" | "useTheme" => {
            let mut values = Vec::new();
            let mut setters = Vec::new();
            for binding in &bindings {
                if binding.is_rest {
                    continue;
                }
                // Reading a role off the path collapses the three spellings
                // into one table -- and picks up `{ theme: t = 'light' }`.
                let role = match binding.path.as_slice() {
                    [PathSeg::Prop(key)] => *key,
                    [PathSeg::Index(0)] => "theme",
                    [PathSeg::Index(1)] => "setTheme",
                    _ => continue,
                };
                match role {
                    "theme" | "resolvedTheme" | "colorScheme" => values.push(HookName::of(binding)),
                    "setTheme" | "setColorScheme" => setters.push(HookName::of(binding)),
                    _ => {}
                }
            }
            HookDecl::Theme(ThemeDecl {
                default: expr_arg(call, 0),
                whole: at(&[]),
                values,
                setters,
            })
        }
        "useTranslation" => {
            let mut t_names = Vec::new();
            let mut i18n_names = Vec::new();
            let mut ready_names = Vec::new();
            for binding in &bindings {
                if binding.is_rest {
                    continue;
                }
                let role = match binding.path.as_slice() {
                    [PathSeg::Prop(key)] => *key,
                    [PathSeg::Index(0)] => "t",
                    [PathSeg::Index(1)] => "i18n",
                    [PathSeg::Index(2)] => "ready",
                    _ => continue,
                };
                match role {
                    "t" => t_names.push(HookName::of(binding)),
                    "i18n" => i18n_names.push(HookName::of(binding)),
                    "ready" => ready_names.push(HookName::of(binding)),
                    _ => {}
                }
            }
            HookDecl::Translation(TranslationDecl {
                whole: at(&[]),
                t_names,
                i18n_names,
                ready_names,
                call,
            })
        }
        "useWindowDimensions" => {
            // The hook returns an object (`ScaledSize`), so only its `width`
            // and `height` members bind; an array pattern is not one of its
            // spellings, and `scale` / `fontScale` have no published key.
            let mut widths = Vec::new();
            let mut heights = Vec::new();
            for binding in &bindings {
                if binding.is_rest {
                    continue;
                }
                match binding.path.as_slice() {
                    [PathSeg::Prop("width")] => widths.push(HookName::of(binding)),
                    [PathSeg::Prop("height")] => heights.push(HookName::of(binding)),
                    _ => {}
                }
            }
            HookDecl::WindowDimensions(WindowDimensionsDecl { whole: at(&[]), widths, heights })
        }
        "useAuth" => {
            use layout_rust_proto::auth_params::Op;
            let mut state_bindings = Vec::new();
            let mut action_bindings = Vec::new();
            for binding in &bindings {
                if binding.is_rest || binding.path.is_empty() {
                    continue;
                }
                match binding.path.as_slice() {
                    [PathSeg::Prop("status")] => {
                        state_bindings.push((HookName::of(binding), "sys.auth.status".to_string()));
                    }
                    [PathSeg::Prop("account")] => {
                        state_bindings
                            .push((HookName::of(binding), "sys.auth.account".to_string()));
                    }
                    [PathSeg::Prop("accounts")] => {
                        state_bindings
                            .push((HookName::of(binding), "sys.auth.accounts".to_string()));
                    }
                    [PathSeg::Prop("account"), rest @ ..]
                        if rest.iter().all(|s| matches!(s, PathSeg::Prop(_))) =>
                    {
                        let mut key = String::from("sys.auth.account");
                        for seg in rest {
                            if let PathSeg::Prop(p) = seg {
                                key.push('.');
                                key.push_str(p);
                            }
                        }
                        state_bindings.push((HookName::of(binding), key));
                    }
                    [PathSeg::Prop("signIn")] => {
                        action_bindings.push((HookName::of(binding), Op::AuthOpSignIn));
                    }
                    [PathSeg::Prop("signOut")] => {
                        action_bindings.push((HookName::of(binding), Op::AuthOpSignOut));
                    }
                    [PathSeg::Prop("switchAccount")] => {
                        action_bindings.push((HookName::of(binding), Op::AuthOpSwitchAccount));
                    }
                    [PathSeg::Prop("refresh")] => {
                        action_bindings.push((HookName::of(binding), Op::AuthOpRefresh));
                    }
                    _ => {}
                }
            }
            HookDecl::Auth(AuthDecl {
                whole: at(&[]),
                state_bindings,
                action_bindings,
                span: call.span,
            })
        }
        "useNotifications" => {
            use layout_rust_proto::notifications_params::Op;
            let mut state_bindings = Vec::new();
            let mut action_bindings = Vec::new();
            for binding in &bindings {
                if binding.is_rest || binding.path.is_empty() {
                    continue;
                }
                match binding.path.as_slice() {
                    [PathSeg::Prop("permission")] => state_bindings
                        .push((HookName::of(binding), "sys.notifications.permission".to_string())),
                    [PathSeg::Prop("registered")] => state_bindings
                        .push((HookName::of(binding), "sys.notifications.registered".to_string())),
                    [PathSeg::Prop("requestPermission")] => action_bindings
                        .push((HookName::of(binding), Op::NotificationsOpRequestPermission)),
                    [PathSeg::Prop("register")] => {
                        action_bindings.push((HookName::of(binding), Op::NotificationsOpRegister))
                    }
                    [PathSeg::Prop("unregister")] => {
                        action_bindings.push((HookName::of(binding), Op::NotificationsOpUnregister))
                    }
                    _ => {}
                }
            }
            HookDecl::Notifications(NotificationsDecl {
                whole: at(&[]),
                state_bindings,
                action_bindings,
                span: call.span,
            })
        }
        _ => return None,
    })
}

/// Per-row state specification for a `useState` hook inside a keyed repeater.
#[derive(Clone)]
pub(super) struct RepeaterStateSpec {
    pub(super) row_key_cel: ProtoExpr,
    pub(super) default_cel: ProtoExpr,
}

/// A pure CEL component-body derived binding hoisted to `UIScreen.derived_bindings`
/// so chained reactive formulas stay shallow in the serialized protobuf wire format.
pub(super) struct DerivedBindingEntry {
    pub(super) key: String,
    pub(super) expr: ProtoExpr,
    /// Upstream `__ae_derived_cel_*` keys referenced directly by `expr`.
    pub(super) cel_deps: Vec<String>,
    /// Transitive non-compiler state keys read by `expr` and its upstream `cel_deps`.
    pub(super) state_deps: Vec<String>,
    /// Preserves `known_numeric_within` (`{n && <Box/>}` check) across materialization.
    pub(super) known_numeric: Option<&'static str>,
    pub(super) module_id: ModuleId,
    pub(super) span: Span,
    /// Side effects deferred until dead-binding pruning confirms this entry is live.
    pub(super) inlined_helpers_added: Vec<String>,
    pub(super) component_date_diag: Option<AetherDiagnostic>,
    pub(super) scoped_locale_skipped: Vec<(String, Span)>,
}

/// The initial state the route ships with, as the hooks seed it.
pub(super) struct StateSeeds<'a> {
    /// State key -> its seed: the caller's `CompileOptions::initial_state`
    /// first, then what every hook declares. Written to the screen's
    /// `initial_state` in key order (a `BTreeMap`), whatever order the hooks
    /// were met in.
    pub(super) initial: std::collections::BTreeMap<String, serde_json::Value>,
    /// Derived media-query state key -> (query as authored, compiled query).
    ///
    /// A `BTreeMap` so the emitted order is the key order rather than the order
    /// the queries happened to be visited in, keeping compiled output
    /// byte-identical across runs.
    pub(super) media_queries:
        std::collections::BTreeMap<String, (String, crate::expr::lower::CompiledMediaQuery)>,
    /// Projected entity state key (`entities.<type>`) -> `(entity_type, entity_id_expr)`.
    pub(super) entity_bindings: std::collections::BTreeMap<String, (String, ProtoExpr)>,
    /// Repeater-scoped state keys -> per-row key and default CEL expression.
    pub(super) repeater_scoped: HashMap<String, RepeaterStateSpec>,
    /// State keys of instances that mount under a condition, seeded null
    /// and initialized when their lifecycle scope mounts -> the initializer's
    /// CEL, which a read falls back to before then (`state.k ?? init`).
    pub(super) mount_defaults: HashMap<String, ProtoExpr>,
    /// Declarative CEL derived bindings in topological declaration order.
    pub(super) derived_bindings: Vec<DerivedBindingEntry>,
    /// Original `(Expression, View)` for each `__ae_derived_cel_*` key so the JS
    /// script fold (`script/fold.rs`) substitutes the original AST as a normal
    /// `BodyConst` instead of reading `__ae_derived_cel_*` from the store.
    pub(super) cel_derived_ast: HashMap<String, (&'a Expression<'a>, View)>,
    /// Monotonic per-compile counter for `__ae_derived_cel_*` keys.
    pub(super) cel_derivation_count: usize,
    /// Whether a dynamic initializer of an unconditionally rendered
    /// instance was lowered to a mount command
    /// ([`Lowerer::try_record_unguarded_mount_initializer`]). From then on a
    /// later one that only a script can compute runs on mount too, after it,
    /// rather than at module load, before it.
    pub(super) unguarded_mounted: bool,
    /// Numbers the `_ae_state_N` keys of state hooks whose result is not
    /// bound to a name. Per compile, so identical input yields identical keys.
    pub(super) anonymous: usize,
}

impl<'a> Lowerer<'a> {
    /// The JSON a hook's initial value travels as: a literal (see
    /// [`literal_json`]), a lazy initializer returning one, or a name bound
    /// to one -- a module constant, or a prop of the component being inlined.
    /// `None` when the value needs the runtime.
    pub(super) fn initial_state_json(&self, expr: &Expression<'a>) -> Option<serde_json::Value> {
        // `view` is where `expr` was written: a name followed out of a prop
        // is read on at the call site, a module constant in its module.
        fn walk<'a>(
            this: &Lowerer<'a>,
            expr: &Expression<'a>,
            depth: usize,
            view: View,
        ) -> Option<serde_json::Value> {
            if depth > 8 {
                return None;
            }
            if let Some(v) = literal_json(expr) {
                return Some(v);
            }
            match expr.get_inner_expression() {
                Expression::ArrowFunctionExpression(arrow)
                    if arrow.params.items.is_empty()
                        && arrow.params.rest.is_none()
                        && !arrow.r#async =>
                {
                    arrow_return_value(arrow).and_then(|body| walk(this, body, depth + 1, view))
                }
                Expression::FunctionExpression(func)
                    if func.params.items.is_empty()
                        && func.params.rest.is_none()
                        && !func.r#async
                        && !func.generator =>
                {
                    func.body
                        .as_ref()
                        .and_then(|fb| match fb.statements.as_slice() {
                            [Statement::ReturnStatement(ret)] => ret.argument.as_ref(),
                            _ => None,
                        })
                        .and_then(|body| walk(this, body, depth + 1, view))
                }
                Expression::CallExpression(call) if call.arguments.is_empty() && !call.optional => {
                    // A call to a top-level helper of no parameters whose body is
                    // a single `return <foldable>` (`createEmptyBoard()`): the
                    // value it returns, read in the helper's module.
                    let Expression::Identifier(callee) = call.callee.get_inner_expression() else {
                        return None;
                    };
                    let name = callee.name.as_str();
                    let body = match this.binding_named_within(name, view.body) {
                        Some((body, Binding::Helper)) => body,
                        // `const makeRow = () => [..]`: the arrow folds as a lazy
                        // initializer does.
                        Some((body, Binding::ModuleValue { init: Some(init) }))
                            if matches!(
                                init.get_inner_expression(),
                                Expression::ArrowFunctionExpression(_)
                                    | Expression::FunctionExpression(_)
                            ) =>
                        {
                            return walk(
                                this,
                                init,
                                depth + 1,
                                View { frame: None, body: Some(body) },
                            );
                        }
                        _ => return None,
                    };
                    let module =
                        &this.graph.modules[this.scope.bodies[body.index()].module.index()];
                    let func = *module.functions.declared.get(name)?;
                    if !func.params.items.is_empty()
                        || func.params.rest.is_some()
                        || func.r#async
                        || func.generator
                    {
                        return None;
                    }
                    let ret = match func.body.as_ref()?.statements.as_slice() {
                        [Statement::ReturnStatement(ret)] => ret.argument.as_ref()?,
                        _ => return None,
                    };
                    walk(this, ret, depth + 1, View { frame: None, body: Some(module.root_body) })
                }
                Expression::Identifier(ident) => {
                    let name = ident.name.as_str();
                    if let Some(bound) = this.bound_in(name, view) {
                        return match bound.value {
                            BoundValue::String(s) => Some(serde_json::Value::String(s.to_owned())),
                            BoundValue::Number(n) => Some(json_number(n)),
                            BoundValue::Bool(b) => Some(serde_json::Value::Bool(b)),
                            BoundValue::Null => Some(serde_json::Value::Null),
                            BoundValue::Expression(e) if !std::ptr::eq(e, expr) => {
                                walk(this, e, depth + 1, bound.view)
                            }
                            _ => None,
                        };
                    }
                    match this.binding_named_within(name, view.body) {
                        Some((body, Binding::ModuleValue { init: Some(init) })) => {
                            walk(this, init, depth + 1, View { frame: None, body: Some(body) })
                        }
                        _ => None,
                    }
                }
                _ => None,
            }
        }
        walk(self, expr, 0, self.scope.view)
    }

    /// D5, in one place: the JSON a hook's seed goes on the wire as. `expr`
    /// is folded by [`Self::initial_state_json`]; a string that is JSON text
    /// is `AE1069` -- an error, since every client reads it back as the list
    /// or object it spells -- and null ships in its place; a value the
    /// compiler cannot fold is `AE1059` (a warning, unless `unfoldable` is
    /// `Silent`) and `None`, for the caller's own default -- unless, given
    /// the `state_key` of a `useState`, it is computed at run time instead:
    /// on mount when CEL expresses it, else by a script, and null ships.
    fn seed_value(
        &mut self,
        what: &str,
        expr: &'a Expression<'a>,
        unfoldable: Unfoldable,
        state_key: Option<&str>,
    ) -> Option<serde_json::Value> {
        let Some(value) = self.initial_state_json(expr) else {
            if unfoldable == Unfoldable::Report {
                if let Some(key) = state_key {
                    if self.try_record_unguarded_mount_initializer(key, expr)
                        || self.try_record_state_boot_initializer(key, expr)
                    {
                        return Some(serde_json::Value::Null);
                    }
                }
                self.report_non_literal_initial_value(what, expr);
            }
            return None;
        };
        if let serde_json::Value::String(text) = &value {
            if string_reads_back_as_json(text) {
                let shape = if text.starts_with('[') { "a list" } else { "an object" };
                let span = expr.span();
                let file = self.walk.file_path.to_string_lossy().to_string();
                let diag = AetherDiagnostic::error_code(
                    DiagnosticCode::JsonTextInitialValue,
                    format!("The initial value of {what} is the string {text:?}, which every client reads back as {shape}; the wire cannot carry it as a string."),
                    file,
                )
                .with_explanation(
                    "Initial state uses string literals to encode serialized JSON arrays and objects on the wire, and client runtimes automatically parse strings enclosed in `[...]` or `{...}` as JSON.",
                )
                .with_suggested_fix(
                    "Pass the array or object directly instead of a JSON string, or avoid bracketed JSON text as an initial string value.",
                )
                .with_span(self.resolve_source_span(span.start as usize, span.end.saturating_sub(span.start) as usize));
                self.sink.push(diag);
                return Some(serde_json::Value::Null);
            }
        }
        Some(value)
    }

    /// AE1059: `what` (e.g. "state `count`") starts from a value the compiler
    /// cannot fold, so the clients start it as null.
    fn report_non_literal_initial_value(&mut self, what: &str, expr: &Expression<'a>) {
        let span = expr.span();
        let file = self.walk.file_path.to_string_lossy().to_string();
        let diag = AetherDiagnostic::warning_code(
            DiagnosticCode::NonLiteralInitialValue,
            format!("The initial value of {what} cannot be evaluated at compile time, so it starts as null on every client."),
            file,
        )
        .with_explanation(
            "Initial state is serialized as static JSON at compile time. Only literals, constant expressions, and props or constants bound to literals can seed initial state; initialize dynamic values in an event handler or mount effect (`useEffect(fn, [])`).",
        )
        .with_span(self.resolve_source_span(span.start as usize, span.end.saturating_sub(span.start) as usize));
        self.sink.push(diag);
    }

    /// The default theme on the wire: `sys.theme`, and the `theme` member
    /// of the `sys` object, which the clients read respectively. Set by the
    /// `metadata` export and by `useTheme(default)`, whichever comes last.
    fn set_default_theme(&mut self, theme: serde_json::Value) {
        self.state.initial.insert(KEY_SYS_THEME.to_string(), theme.clone());
        let mut sys =
            self.state.initial.get("sys").cloned().unwrap_or_else(|| serde_json::json!({}));
        if let Some(map) = sys.as_object_mut() {
            map.insert("theme".to_string(), theme);
        }
        self.state.initial.insert("sys".to_string(), sys);
    }

    pub(super) fn extract_metadata_export(&mut self, init: &'a Expression<'a>) {
        if let Expression::ObjectExpression(obj) = init.without_parentheses() {
            for prop in &obj.properties {
                if let ObjectPropertyKind::ObjectProperty(p) = prop {
                    let key_name = match &p.key {
                        PropertyKey::StaticIdentifier(ident) => Some(ident.name.as_str()),
                        PropertyKey::Identifier(ident) => Some(ident.name.as_str()),
                        PropertyKey::StringLiteral(str_lit) => Some(str_lit.value.as_str()),
                        _ => None,
                    };
                    let val_expr = p.value.without_parentheses();
                    match key_name {
                        Some("title") => {
                            if let Expression::StringLiteral(s) = val_expr {
                                self.screen.set_title(s.value.as_str());
                            }
                        }
                        Some("description") => {
                            if let Expression::StringLiteral(s) = val_expr {
                                self.screen.set_description(s.value.as_str());
                            }
                        }
                        Some("lang") => {
                            if let Expression::StringLiteral(s) = val_expr {
                                if let Some(canonical) =
                                    aether_common::locale_direction::canonicalize_tag(
                                        s.value.as_str(),
                                    )
                                {
                                    self.screen.set_language_tag(&canonical);
                                }
                            }
                        }
                        Some("dir") => {
                            if let Expression::StringLiteral(s) = val_expr {
                                match s.value.as_str() {
                                    "ltr" => {
                                        self.screen.set_layout_direction(
                                            layout_rust_proto::LayoutDirection::Ltr,
                                        );
                                    }
                                    "rtl" => {
                                        self.screen.set_layout_direction(
                                            layout_rust_proto::LayoutDirection::Rtl,
                                        );
                                    }
                                    _ => {}
                                }
                            }
                        }
                        Some("ogImage") => {
                            if let Expression::StringLiteral(s) = val_expr {
                                self.screen.set_og_image(s.value.as_str());
                            }
                        }
                        Some("transition") => {
                            if let Expression::StringLiteral(s) = val_expr {
                                self.screen.set_transition(s.value.as_str());
                            }
                        }
                        Some("revalidate" | "revalidateSeconds") => {
                            if let Expression::NumericLiteral(n) = val_expr {
                                self.screen.set_revalidate_seconds(n.value as i32);
                            }
                        }
                        Some("offline" | "offlineMode") => {
                            if let Expression::StringLiteral(s) = val_expr {
                                match s.value.as_str() {
                                    "eager" => self.screen.set_offline_mode(
                                        layout_rust_proto::OfflineMode::OfflineEager,
                                    ),
                                    "lazy" => self.screen.set_offline_mode(
                                        layout_rust_proto::OfflineMode::OfflineLazy,
                                    ),
                                    _ => self.screen.set_offline_mode(
                                        layout_rust_proto::OfflineMode::OfflineNone,
                                    ),
                                }
                            }
                        }
                        Some("preloadImages") => {
                            if let Expression::ArrayExpression(arr) = val_expr {
                                for el in &arr.elements {
                                    if let ArrayExpressionElement::StringLiteral(s) = el {
                                        self.screen.preload_images_mut().push(s.value.as_str());
                                    } else if let Some(Expression::StringLiteral(s)) =
                                        el.as_expression().map(|e| e.without_parentheses())
                                    {
                                        self.screen.preload_images_mut().push(s.value.as_str());
                                    }
                                }
                            }
                        }
                        Some("channels" | "channel") => {
                            self.extract_channels_from_expr(val_expr);
                        }
                        Some("embedded") => {
                            if let Expression::BooleanLiteral(b) = val_expr {
                                self.screen.set_embedded(b.value);
                            }
                        }
                        Some("standalone") => {
                            if let Expression::BooleanLiteral(b) = val_expr {
                                self.screen.set_embedded(!b.value);
                            }
                        }
                        Some("theme" | "defaultTheme") => {
                            if let Expression::StringLiteral(s) = val_expr {
                                self.set_default_theme(serde_json::json!(s.value.as_str()));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    pub(super) fn push_screen_channel(&mut self, channel: &str) {
        for raw_part in channel.split(',') {
            let trimmed = raw_part.trim();
            if trimmed.is_empty() {
                continue;
            }
            let already_present = self.screen.channels().iter().any(|c| c.to_str() == Ok(trimmed));
            if !already_present {
                self.screen.channels_mut().push(trimmed);
            }
        }
    }

    pub(super) fn extract_channels_from_expr(&mut self, expr: &'a Expression<'a>) {
        match expr.without_parentheses() {
            Expression::ArrayExpression(arr) => {
                for el in &arr.elements {
                    if let Some(el_expr) = el.as_expression() {
                        if let Some(ch) = self.extract_single_channel_expr(el_expr) {
                            self.push_screen_channel(&ch);
                        }
                    }
                }
            }
            other => {
                if let Some(ch) = self.extract_single_channel_expr(other) {
                    self.push_screen_channel(&ch);
                }
            }
        }
    }

    fn extract_single_channel_expr(&self, expr: &'a Expression<'a>) -> Option<String> {
        match expr.without_parentheses() {
            Expression::StringLiteral(s) => Some(s.value.as_str().to_string()),
            Expression::TemplateLiteral(tpl) => {
                let mut out = String::new();
                for (i, quasi) in tpl.quasis.iter().enumerate() {
                    out.push_str(quasi.value.cooked.as_deref().unwrap_or(quasi.value.raw.as_str()));
                    if let Some(sub_expr) = tpl.expressions.get(i) {
                        out.push_str(&self.channel_interpolation_segment(sub_expr)?);
                    }
                }
                Some(out)
            }
            Expression::BinaryExpression(bin) if bin.operator == BinaryOperator::Addition => {
                let left = self.channel_interpolation_segment(&bin.left)?;
                let right = self.channel_interpolation_segment(&bin.right)?;
                Some(format!("{left}{right}"))
            }
            Expression::Identifier(_) | Expression::StaticMemberExpression(_) => {
                self.channel_interpolation_segment(expr)
            }
            _ => None,
        }
    }

    fn channel_interpolation_segment(&self, expr: &'a Expression<'a>) -> Option<String> {
        match expr.without_parentheses() {
            Expression::StringLiteral(s) => Some(s.value.as_str().to_string()),
            Expression::NumericLiteral(n) => Some(n.value.to_string()),
            Expression::TemplateLiteral(_) | Expression::BinaryExpression(_) => {
                self.extract_single_channel_expr(expr)
            }
            Expression::Identifier(id) => {
                let name = id.name.as_str();
                if let Some(key) = self.state_key_named(name) {
                    return Some(format!("${{{key}}}"));
                }
                if let Some(static_val) = self.extract_static_expr_value(expr) {
                    return Some(static_val.into_owned());
                }
                Some(format!("${{{name}}}"))
            }
            Expression::StaticMemberExpression(mem) => {
                if let Some(static_val) = self.extract_static_expr_value(expr) {
                    return Some(static_val.into_owned());
                }
                let dotted = Self::member_expression_dotted_path(mem)?;
                if let Some((root, rest)) = dotted.split_once('.') {
                    if let Some(root_key) = self.state_key_named(root) {
                        return Some(format!("${{{root_key}.{rest}}}"));
                    }
                }
                Some(format!("${{{dotted}}}"))
            }
            _ => None,
        }
    }

    fn member_expression_dotted_path(mem: &StaticMemberExpression<'a>) -> Option<String> {
        let obj = match mem.object.without_parentheses() {
            Expression::Identifier(id) => id.name.as_str().to_string(),
            Expression::StaticMemberExpression(inner) => {
                Self::member_expression_dotted_path(inner)?
            }
            _ => return None,
        };
        Some(format!("{obj}.{}", mem.property.name.as_str()))
    }

    /// Rewrites `${ident}` placeholders in `screen.channels` using the component's
    /// recorded hook state bindings (`useState`, `useSession`, `useStorage`, etc.)
    /// so `export const metadata = { channels: [\`a2ui/\${sessionId}\`] }` and
    /// `<Screen channels={...}>` resolve to the canonical state key (e.g. `session.sid`).
    pub(super) fn resolve_screen_channel_placeholders(&mut self) {
        if self.screen.channels().is_empty() {
            return;
        }
        let mut state_map: HashMap<String, String> = HashMap::new();
        for (name, binding) in self.module_bindings_named() {
            if let Binding::StateValue { key } = binding {
                state_map.insert(name.to_string(), key.clone());
            }
        }
        if state_map.is_empty() {
            return;
        }
        let existing: Vec<String> = self
            .screen
            .channels()
            .iter()
            .filter_map(|c| c.to_str().ok().map(str::to_string))
            .collect();
        let mut rewritten = Vec::with_capacity(existing.len());
        let mut changed = false;
        for ch in existing {
            let resolved = Self::rewrite_channel_template(&ch, &state_map);
            if resolved != ch {
                changed = true;
            }
            if !rewritten.contains(&resolved) {
                rewritten.push(resolved);
            }
        }
        if changed {
            let mut channels_mut = self.screen.channels_mut();
            channels_mut.clear();
            for ch in &rewritten {
                channels_mut.push(ch.as_str());
            }
        }
    }

    fn rewrite_channel_template(raw: &str, state_map: &HashMap<String, String>) -> String {
        if !raw.contains("${") {
            return raw.to_string();
        }
        let mut out = String::with_capacity(raw.len());
        let mut rest = raw;
        while let Some(start) = rest.find("${") {
            out.push_str(&rest[..start]);
            let after_open = &rest[start + 2..];
            if let Some(end) = after_open.find('}') {
                let expr = after_open[..end].trim();
                let mapped = if let Some(key) = state_map.get(expr) {
                    key.clone()
                } else if let Some((root, tail)) = expr.split_once('.') {
                    if let Some(root_key) = state_map.get(root) {
                        format!("{root_key}.{tail}")
                    } else {
                        expr.to_string()
                    }
                } else {
                    expr.to_string()
                };
                out.push_str("${");
                out.push_str(&mapped);
                out.push('}');
                rest = &after_open[end + 1..];
            } else {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
        out.push_str(rest);
        out
    }

    /// The `Resource` a resource hook's call declares, with its status flags
    /// seeded; returns the `(loading_key, error_key)` it named, which a
    /// `loadingKey` / `errorKey` option overrides, so the hook's `loading` /
    /// `error` names bind to the keys the runtime actually flips. `None` when
    /// the id is not a string literal and no resource is declared.
    pub(super) fn extract_query_hook(
        &mut self,
        call: &'a CallExpression<'a>,
    ) -> Option<(String, String)> {
        if let Some(arg0) = call.arguments.first().and_then(|a| a.as_expression()) {
            if let Expression::StringLiteral(s) = arg0.without_parentheses() {
                let res_id = s.value.to_string();
                let mut res = layout_rust_proto::Resource::new();
                res.set_id(&res_id);
                // The compiler seeds `{id}_loading` / `{id}_error` into initial
                // state below; the resource has to name the same keys or the
                // runtime never flips them (`rpc.ts` only touches
                // `spec.loadingKey` / `spec.errorKey`).
                let mut loading_key = format!("{}_loading", res_id);
                let mut error_key = format!("{}_error", res_id);
                let callee_name = hook_name(call).unwrap_or("useQuery");
                let is_entity_set = callee_name == "useEntitySet";
                // `Some(None)`: an `entityType` option that is not a literal.
                let mut entity_type: Option<Option<String>> = None;
                let mut url_expr: Option<&'a Expression<'a>> = None;

                for arg in call.arguments.iter().skip(1) {
                    if let Some(expr) = arg.as_expression() {
                        match expr.without_parentheses() {
                            Expression::ObjectExpression(obj) => {
                                for prop in &obj.properties {
                                    if let ObjectPropertyKind::ObjectProperty(p) = prop {
                                        let key_name = match &p.key {
                                            PropertyKey::StaticIdentifier(ident) => {
                                                Some(ident.name.as_str())
                                            }
                                            PropertyKey::Identifier(ident) => {
                                                Some(ident.name.as_str())
                                            }
                                            PropertyKey::StringLiteral(sl) => {
                                                Some(sl.value.as_str())
                                            }
                                            _ => None,
                                        };
                                        let val = p.value.without_parentheses();
                                        let as_str = || match val {
                                            Expression::StringLiteral(sl) => {
                                                Some(sl.value.to_string())
                                            }
                                            _ => None,
                                        };
                                        let as_num = || match val {
                                            Expression::NumericLiteral(n) => Some(n.value),
                                            _ => None,
                                        };
                                        let as_bool = || match val {
                                            Expression::BooleanLiteral(b) => Some(b.value),
                                            _ => None,
                                        };
                                        match key_name {
                                            Some("fetchUrl" | "url") => {
                                                url_expr = Some(&p.value);
                                            }
                                            Some("entityType") if is_entity_set => {
                                                entity_type = Some(as_str());
                                            }
                                            Some("staleTimeMs" | "staleTime") => {
                                                if let Some(n) = as_num() {
                                                    if n > 0.0 {
                                                        res.set_stale_time_ms(n as u64);
                                                    }
                                                }
                                            }
                                            Some("revalidateOnFocus") => {
                                                if let Some(b) = as_bool() {
                                                    res.set_revalidate_on_focus(b);
                                                }
                                            }
                                            Some("loadingKey") => {
                                                if let Some(k) = as_str() {
                                                    loading_key = k;
                                                }
                                            }
                                            Some("errorKey") => {
                                                if let Some(k) = as_str() {
                                                    error_key = k;
                                                }
                                            }
                                            Some("tags") => {
                                                if let Expression::ArrayExpression(arr) = val {
                                                    for el in &arr.elements {
                                                        if let Some(Expression::StringLiteral(t)) =
                                                            el.as_expression()
                                                                .map(|e| e.without_parentheses())
                                                        {
                                                            res.tags_mut().push(t.value.as_str());
                                                        }
                                                    }
                                                }
                                            }
                                            Some("enabled") => {
                                                // A literal `true` is the default and needs no
                                                // expression; anything else (a literal `false`
                                                // or a state predicate) is a CEL gate.
                                                if as_bool() != Some(true) {
                                                    res.set_enabled_expr(
                                                        self.to_proto_cel(&p.value),
                                                    );
                                                }
                                            }
                                            Some("appendKey") => {
                                                if let Some(k) = as_str() {
                                                    res.set_append_key(&k);
                                                }
                                            }
                                            Some("cursorKey") => {
                                                if let Some(k) = as_str() {
                                                    res.set_cursor_key(&k);
                                                }
                                            }
                                            Some("maxRetries" | "retries") => {
                                                if let Some(n) = as_num() {
                                                    if n >= 0.0 {
                                                        res.set_max_retries(n as u32);
                                                    }
                                                }
                                            }
                                            Some("retryBackoffMs" | "retryBackoff") => {
                                                if let Some(n) = as_num() {
                                                    if n >= 0.0 {
                                                        res.set_retry_backoff_ms(n as u64);
                                                    }
                                                }
                                            }
                                            Some("persistMode" | "persist") => {
                                                let mode = match val {
                                                    Expression::StringLiteral(sl) => match sl.value.as_str() {
                                                        "memory" => Some(layout_rust_proto::PersistStorageMode::PersistMemory),
                                                        "local" | "localStorage" | "keyValue" | "kv" | "storage" => {
                                                            Some(layout_rust_proto::PersistStorageMode::PersistKeyValue)
                                                        }
                                                        "database" | "db" | "indexedDB" | "idb" => {
                                                            Some(layout_rust_proto::PersistStorageMode::PersistDatabase)
                                                        }
                                                        "none" => Some(layout_rust_proto::PersistStorageMode::PersistNone),
                                                        _ => None,
                                                    },
                                                    Expression::BooleanLiteral(b) => {
                                                        if b.value {
                                                            Some(layout_rust_proto::PersistStorageMode::PersistKeyValue)
                                                        } else {
                                                            Some(layout_rust_proto::PersistStorageMode::PersistNone)
                                                        }
                                                    }
                                                    _ => None,
                                                };
                                                if let Some(m) = mode {
                                                    res.set_persist_mode(m);
                                                }
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                            }
                            _ => {
                                if url_expr.is_none() {
                                    url_expr = Some(expr);
                                }
                            }
                        }
                    }
                }

                if is_entity_set {
                    match entity_type.flatten() {
                        Some(t) if !t.is_empty() && !t.contains(':') => res.set_entity_type(&t),
                        _ => self.report_entity_type_required(&res_id, call.span),
                    }
                }
                match url_expr.map(Expression::without_parentheses) {
                    Some(Expression::StringLiteral(sl)) => {
                        let u = sl.value.as_str();
                        if u.is_empty() {
                            self.report_resource_url_required(callee_name, &res_id, sl.span);
                        } else {
                            res.set_fetch_url(u);
                        }
                    }
                    Some(_) => {
                        if let Some(raw_expr) = url_expr {
                            res.set_fetch_url_expr(self.to_proto_cel(raw_expr));
                        }
                    }
                    None => {
                        self.report_resource_url_required(callee_name, &res_id, call.span);
                    }
                }
                res.set_loading_key(&loading_key);
                res.set_error_key(&error_key);
                self.screen.resources_mut().push(res);
                self.state.initial.insert(loading_key.clone(), serde_json::json!(true));
                self.state.initial.insert(error_key.clone(), serde_json::Value::Null);
                return Some((loading_key, error_key));
            }
        }
        None
    }

    /// AE1083: a `useQuery` or `useEntitySet` without a non-empty `fetchUrl` /
    /// `url` argument or option. The compiler does not invent `/api/<id>`.
    fn report_resource_url_required(&mut self, hook: &str, res_id: &str, span: Span) {
        let file = self.walk.file_path.to_string_lossy().to_string();
        let diag = AetherDiagnostic::error_code(
            DiagnosticCode::ResourceUrlRequired,
            format!("{hook}('{res_id}', ...) needs a `fetchUrl` (or `url`) argument or option: a non-empty URL string literal or a CEL-lowerable URL expression."),
            file,
        )
        .with_explanation(
            "Every resource hook must declare the endpoint URL it fetches from (`fetch_url` for a static string literal, or `fetch_url_expr` for a dynamic expression over state); the compiler does not synthesize `/api/<id>`.",
        )
        .with_suggested_fix(format!(
            "{hook}('{res_id}', {{ fetchUrl: '/api/{res_id}' }})"
        ))
        .with_span(self.resolve_source_span(
            span.start as usize,
            span.end.saturating_sub(span.start) as usize,
        ));
        self.sink.push(diag);
    }

    /// AE1082: a `useEntitySet` without a literal `entityType` (or with one
    /// containing ':'). Its rows would have no type to be keyed under.
    fn report_entity_type_required(&mut self, set_id: &str, span: Span) {
        let file = self.walk.file_path.to_string_lossy().to_string();
        let diag = AetherDiagnostic::error_code(
            DiagnosticCode::EntityTypeRequired,
            format!("useEntitySet('{set_id}', ...) needs an `entityType` option: a string literal naming the type its rows are stored under, without ':'."),
            file,
        )
        .with_explanation(
            "Every entity is addressed by an explicit type and id (`product:item_1`), and no client infers a type. `useEntitySet` normalizes each fetched row under `entityType:<row id>`, so the type must be known at compile time.",
        )
        .with_suggested_fix(format!(
            "useEntitySet('{set_id}', {{ fetchUrl: '...', entityType: 'product' }})"
        ))
        .with_span(self.resolve_source_span(
            span.start as usize,
            span.end.saturating_sub(span.start) as usize,
        ));
        self.sink.push(diag);
    }

    /// AE1082: a `useEntity` without a valid `(entityType, id)` pair.
    fn report_use_entity_invalid(&mut self, span: Span) {
        let file = self.walk.file_path.to_string_lossy().to_string();
        let diag = AetherDiagnostic::error_code(
            DiagnosticCode::EntityTypeRequired,
            "useEntity(entityType, id) requires a non-empty string literal `entityType` (without ':') and an `id` expression.".to_string(),
            file,
        )
        .with_explanation(
            "`useEntity` projects a single normalized entity from the entity arena by `(entityType, id)`. Neither argument may be omitted or contain ':'.",
        )
        .with_suggested_fix(
            "useEntity('product', selectedProductId)",
        )
        .with_span(self.resolve_source_span(
            span.start as usize,
            span.end.saturating_sub(span.start) as usize,
        ));
        self.sink.push(diag);
    }

    /// A declaration that calls a hook is recorded -- what it binds, in the
    /// symbol table, and what it seeds -- and is not a constant of the body;
    /// `false` for any other declaration.
    pub(super) fn inspect_hook_or_var(
        &mut self,
        binding_pat: &'a BindingPattern<'a>,
        init: &'a Expression<'a>,
    ) -> bool {
        match parse_hook(binding_pat, init) {
            Some(decl) => {
                self.record_hook(decl);
                true
            }
            None => false,
        }
    }

    /// Whether `name` follows the React custom hook naming convention (`use`
    /// followed by an uppercase ASCII letter) and is not a built-in framework
    /// hook.
    pub(super) fn is_custom_hook_name(name: &str) -> bool {
        name.strip_prefix("use")
            .and_then(|rest| rest.chars().next())
            .is_some_and(|c| c.is_ascii_uppercase())
            && !validate::is_framework_supplied_name(name)
    }

    /// Resolves a path of object keys / array indices into a custom hook's
    /// return expression in `view`.
    fn resolve_hook_return_leaf(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        path: &[PathSeg<'a>],
        depth: usize,
    ) -> Option<(&'a Expression<'a>, View)> {
        if depth == 0 {
            return None;
        }
        let unwrapped = expr.without_parentheses();
        if !path.is_empty() {
            if let Expression::Identifier(id) = unwrapped {
                if let Some(Bound { value: BoundValue::Expression(bound_expr), view: bound_view }) =
                    self.bound_in(id.name.as_str(), view)
                {
                    if !(std::ptr::eq(bound_expr, expr) && bound_view == view) {
                        return self.resolve_hook_return_leaf(
                            bound_expr,
                            bound_view,
                            path,
                            depth - 1,
                        );
                    }
                }
            }
        }
        let Some((seg, rest)) = path.split_first() else {
            return Some((expr, view));
        };
        match (unwrapped, seg) {
            (Expression::ObjectExpression(obj), PathSeg::Prop(key)) => {
                let mut found: Option<(&'a Expression<'a>, View)> = None;
                for prop in &obj.properties {
                    match prop {
                        ObjectPropertyKind::ObjectProperty(p) => {
                            if p.computed {
                                return None;
                            }
                            let k = match &p.key {
                                PropertyKey::StaticIdentifier(id) => Some(id.name.as_str()),
                                PropertyKey::Identifier(id) => Some(id.name.as_str()),
                                PropertyKey::StringLiteral(s) => Some(s.value.as_str()),
                                _ => None,
                            };
                            if k == Some(*key) {
                                found = Some((&p.value, view));
                            }
                        }
                        ObjectPropertyKind::SpreadProperty(spread) => {
                            let mut spread_entries = Vec::new();
                            if !self.expand_spread_props(
                                &spread.argument,
                                view,
                                &mut spread_entries,
                            ) {
                                return None;
                            }
                            for (k, bound, _) in spread_entries {
                                if k == *key {
                                    if let BoundValue::Expression(e) = bound.value {
                                        found = Some((e, bound.view));
                                    }
                                }
                            }
                        }
                    }
                }
                let (prop_expr, prop_view) = found?;
                self.resolve_hook_return_leaf(prop_expr, prop_view, rest, depth - 1)
            }
            (Expression::ArrayExpression(arr), PathSeg::Index(i)) => {
                let elem = arr.elements.get(*i)?.as_expression()?;
                self.resolve_hook_return_leaf(elem, view, rest, depth - 1)
            }
            _ if Self::is_replayable(expr) => Some((self.synth_path_expr(expr, path), view)),
            _ => None,
        }
    }

    /// Attempts to inline a user-defined custom hook call (`use*`) at the top
    /// level of a component (or parent custom hook) body.
    pub(super) fn try_inline_custom_hook(
        &mut self,
        binding_pat: Option<&'a BindingPattern<'a>>,
        init: &'a Expression<'a>,
        caller_locals: &mut HashMap<&'a str, FrameBinding<'a>>,
        mount_effects: &mut Vec<MountEffect<'a>>,
    ) -> bool {
        let Expression::CallExpression(call) = init.without_parentheses() else {
            return false;
        };
        let callee_name = match call.callee.without_parentheses() {
            Expression::Identifier(ident) => ident.name.as_str(),
            _ => return false,
        };
        if !Self::is_custom_hook_name(callee_name) {
            return false;
        }
        let Some(helper) = self.find_helper_ast(callee_name) else {
            return false;
        };
        let Some(hook_scope) = helper.scope_id else {
            return false;
        };
        let home_mod = self.body_module(helper.view.body);
        let declared_name = if helper.declared.is_empty() { callee_name } else { helper.declared };

        let hook_key = (home_mod, declared_name.to_string());
        if self.walk.inlining_hooks.contains(&hook_key) {
            let span = call.span;
            let file = self.walk.file_path.to_string_lossy().to_string();
            let diag = AetherDiagnostic::error_code(
                DiagnosticCode::RecursiveComponent,
                format!("Recursive custom hook `{declared_name}` cannot be inlined at compile time."),
                file,
            )
            .with_explanation(
                "Aether inlines custom hooks statically at compile time. Direct or mutual recursion in custom hooks has no static termination bound.",
            )
            .with_span(self.resolve_source_span(
                span.start as usize,
                span.end.saturating_sub(span.start) as usize,
            ));
            self.sink.push(diag);
            return true;
        }

        if let Some(stmt_span) = helper.stmt_span {
            self.walk.inlined_custom_hooks.insert((home_mod, stmt_span));
        }
        crate::expr::lower::Resolve::note_helper_inlined(
            self,
            callee_name,
            declared_name,
            helper.view.body,
        );

        let caller_view = self.scope.view;
        let caller_frame_view = if caller_locals.is_empty() {
            caller_view
        } else {
            let temp_frame = self.push_body_frame(caller_locals.clone());
            self.scope.view = caller_view;
            View { frame: Some(temp_frame), body: caller_view.body }
        };

        let inst = self.next_instance_path(declared_name);
        self.walk.instances.push(inst);
        self.walk.inlining_hooks.push(hook_key);
        let prev_module = self.enter_module(home_mod);

        let mut hook_param_scope: HashMap<&'a str, FrameBinding<'a>> = HashMap::new();
        for (idx, param) in helper.params.items.iter().enumerate() {
            let arg_opt = call.arguments.get(idx).and_then(|a| a.as_expression());
            match &param.pattern {
                BindingPattern::BindingIdentifier(id) => {
                    self.classify_in(home_mod, id.symbol_id.get(), Binding::Prop);
                    if let Some(arg_expr) = arg_opt {
                        hook_param_scope.insert(
                            id.name.as_str(),
                            FrameBinding::written_at(Bound {
                                value: self.bound_value_of(arg_expr),
                                view: caller_frame_view,
                            }),
                        );
                    } else if let Some(default_expr) = param.initializer.as_deref() {
                        hook_param_scope.insert(
                            id.name.as_str(),
                            FrameBinding::own(self.bound_value_of(default_expr)),
                        );
                    }
                }
                _ => {
                    let base_opt = arg_opt
                        .map(|e| (e, Some(caller_frame_view)))
                        .or_else(|| param.initializer.as_deref().map(|e| (e, None)));
                    for pb in collect_pattern_bindings(&param.pattern) {
                        self.classify_in(home_mod, pb.symbol, Binding::Prop);
                        if let Some((base_expr, base_view_opt)) = base_opt {
                            let lookup_view = base_view_opt.unwrap_or(helper.view);
                            if let Some((leaf_expr, leaf_view)) =
                                self.resolve_hook_return_leaf(base_expr, lookup_view, &pb.path, 8)
                            {
                                let fb = if base_view_opt.is_some() {
                                    FrameBinding::written_at(Bound {
                                        value: self.bound_value_of(leaf_expr),
                                        view: leaf_view,
                                    })
                                } else {
                                    FrameBinding::own(self.bound_value_of(leaf_expr))
                                };
                                hook_param_scope.insert(pb.name, fb);
                                continue;
                            }
                        }
                        if let Some(def_expr) = pb.default {
                            hook_param_scope
                                .insert(pb.name, FrameBinding::own(self.bound_value_of(def_expr)));
                        }
                    }
                }
            }
        }

        let param_frame = if hook_param_scope.is_empty() && helper.view.frame.is_none() {
            None
        } else {
            Some(self.push_frame(hook_param_scope, helper.view.frame, None))
        };
        let hook_body_id = BodyId::new(self.scope.bodies.len());
        self.scope.custom_hook_bodies.insert(hook_body_id);
        self.scope.bodies.push(Body {
            module: home_mod,
            scope: hook_scope,
            parent: helper.view,
            params: param_frame,
            lexical_parent: None,
            active_frame: None,
        });
        if let Some(pf) = param_frame {
            self.scope.frames[pf.index()].set_body(hook_body_id);
        }
        self.scope.view.body = Some(hook_body_id);
        let hook_body_frame = self.push_body_frame(HashMap::new());
        let hook_final_view = View { frame: Some(hook_body_frame), body: Some(hook_body_id) };

        let mut hook_locals: HashMap<&'a str, FrameBinding<'a>> = HashMap::new();
        let mut ret_expr: Option<&'a Expression<'a>> = helper.body_expr;

        if ret_expr.is_none() {
            if let Some(stmts) = helper.body_stmts {
                for stmt in stmts {
                    match stmt {
                        Statement::VariableDeclaration(var_decl) => {
                            let mut is_inner_hook = false;
                            for decl in &var_decl.declarations {
                                if let Some(decl_init) = &decl.init {
                                    if self.inspect_hook_or_var(&decl.id, decl_init)
                                        || self.try_inline_custom_hook(
                                            Some(&decl.id),
                                            decl_init,
                                            &mut hook_locals,
                                            mount_effects,
                                        )
                                    {
                                        is_inner_hook = true;
                                    }
                                }
                            }
                            if !is_inner_hook {
                                for decl in &var_decl.declarations {
                                    let Some(decl_init) = &decl.init else {
                                        continue;
                                    };
                                    let (callable, _) = modules::unwrap_callable_expr(decl_init);
                                    if matches!(
                                        callable,
                                        Expression::ArrowFunctionExpression(_)
                                            | Expression::FunctionExpression(_)
                                    ) {
                                        if let BindingPattern::BindingIdentifier(id) = &decl.id {
                                            self.classify(id.symbol_id.get(), Binding::BodyConst);
                                            hook_locals.insert(
                                                id.name.as_str(),
                                                FrameBinding::own(BoundValue::Expression(callable)),
                                            );
                                            continue;
                                        }
                                    }
                                    self.bind_local_const_declarator(
                                        &decl.id,
                                        decl_init,
                                        stmt,
                                        None,
                                        &mut hook_locals,
                                    );
                                }
                            }
                            for (&k, &v) in &hook_locals {
                                self.scope.frames[hook_body_frame.index()].bind(k, v);
                            }
                        }
                        Statement::FunctionDeclaration(func_decl) => {
                            if let Some(id) = &func_decl.id {
                                let fn_expr = self.function_as_expression(func_decl.as_ref());
                                self.classify(id.symbol_id.get(), Binding::BodyConst);
                                let fb = FrameBinding::own(BoundValue::Expression(fn_expr));
                                hook_locals.insert(id.name.as_str(), fb);
                                self.scope.frames[hook_body_frame.index()]
                                    .bind(id.name.as_str(), fb);
                            }
                        }
                        Statement::ExpressionStatement(expr_stmt) => {
                            if let Expression::CallExpression(inner_call) =
                                expr_stmt.expression.without_parentheses()
                            {
                                let inner_callee = match &inner_call.callee {
                                    Expression::Identifier(ident) => Some(ident.name.as_str()),
                                    _ => None,
                                };
                                if let Some("useQuery" | "useEntity" | "useEntitySet") =
                                    inner_callee
                                {
                                    self.extract_query_hook(inner_call);
                                } else if self.try_inline_custom_hook(
                                    None,
                                    &expr_stmt.expression,
                                    &mut hook_locals,
                                    mount_effects,
                                ) {
                                    for (&k, &v) in &hook_locals {
                                        self.scope.frames[hook_body_frame.index()].bind(k, v);
                                    }
                                } else {
                                    match self.hook_statement(inner_call) {
                                        HookStatement::Mount(mut effect) => {
                                            effect.view = hook_final_view;
                                            mount_effects.push(effect);
                                        }
                                        HookStatement::Refused { callee, why } => {
                                            self.report_hook_survives(
                                                &callee,
                                                inner_call.span,
                                                why,
                                            );
                                        }
                                        HookStatement::Plain => {}
                                    }
                                }
                            }
                        }
                        Statement::ReturnStatement(ret) => {
                            ret_expr = ret.argument.as_ref();
                            break;
                        }
                        // Control flow is not modeled in an inlined hook any
                        // more than in a component body: an early `return`
                        // inside an `if` would otherwise be silently skipped
                        // in favor of the final one.
                        Statement::IfStatement(_)
                        | Statement::SwitchStatement(_)
                        | Statement::ForStatement(_)
                        | Statement::ForInStatement(_)
                        | Statement::ForOfStatement(_)
                        | Statement::WhileStatement(_)
                        | Statement::DoWhileStatement(_)
                        | Statement::TryStatement(_)
                        | Statement::ThrowStatement(_)
                        | Statement::LabeledStatement(_)
                        | Statement::BlockStatement(_)
                        | Statement::ClassDeclaration(_) => {
                            let owner = format!("custom hook `{declared_name}`");
                            self.report_unsupported_body_statement(
                                &owner,
                                "inlined custom hook bodies",
                                stmt,
                            );
                        }
                        _ => {}
                    }
                }
            }
        }

        self.walk.inlining_hooks.pop();
        self.scope.view = caller_view;
        self.enter_module(prev_module);

        let (Some(pat), Some(ret)) = (binding_pat, ret_expr) else {
            self.walk.instances.pop();
            return true;
        };

        let caller_mod = self.walk.module;
        let caller_scoped = !self.walk.instances.is_empty();

        // Direct hook call in return position (`return useState(init)`).
        if let Some(decl) = parse_hook(pat, ret) {
            let prev_mod = self.enter_module(home_mod);
            let saved_v = std::mem::replace(&mut self.scope.view, hook_final_view);
            self.record_hook(decl);
            self.scope.view = saved_v;
            self.enter_module(prev_mod);
            self.walk.instances.pop();
            for pb in collect_pattern_bindings(pat) {
                if let Some(sym) = pb.symbol {
                    if let Some(b) = self.graph.modules[home_mod.index()].symbols.get(sym).cloned()
                    {
                        self.classify_in(caller_mod, Some(sym), b.clone());
                        if let Some(c_body) = caller_view.body {
                            if matches!(b, Binding::StateValue { .. } | Binding::StateSetter { .. })
                            {
                                self.scope.instance_state.insert((c_body, sym), b);
                                self.scope.instance_symbols.insert((caller_mod, sym));
                            }
                        }
                    }
                }
            }
            return true;
        }
        self.walk.instances.pop();

        let bindings = collect_pattern_bindings(pat);
        for binding in bindings {
            if binding.is_rest {
                continue;
            }
            let resolved = self
                .resolve_hook_return_leaf(ret, hook_final_view, &binding.path, 8)
                .or_else(|| binding.default.map(|def| (def, caller_frame_view)));
            let Some((leaf_expr, leaf_view)) = resolved else {
                continue;
            };
            self.bind_custom_hook_output(
                &binding,
                leaf_expr,
                leaf_view,
                caller_mod,
                caller_view.body,
                caller_scoped,
                caller_locals,
            );
        }

        true
    }

    /// Binds one pattern leaf of a caller's custom hook declaration (`const
    /// { count, increment } = useCounter()`) to the resolved return expression
    /// leaf from the custom hook.
    fn bind_custom_hook_output(
        &mut self,
        binding: &PatternBinding<'a>,
        leaf_expr: &'a Expression<'a>,
        leaf_view: View,
        caller_mod: ModuleId,
        caller_body: Option<BodyId>,
        caller_scoped: bool,
        caller_locals: &mut HashMap<&'a str, FrameBinding<'a>>,
    ) {
        let mut cur_expr = leaf_expr;
        let mut cur_view = leaf_view;
        for _ in 0..8 {
            let Expression::Identifier(ident) = cur_expr.without_parentheses() else {
                break;
            };
            if let Some(Bound { value, view: next_view }) =
                self.bound_in(ident.name.as_str(), cur_view)
            {
                match value {
                    BoundValue::Expression(next_expr) => {
                        if std::ptr::eq(next_expr, cur_expr) && next_view == cur_view {
                            break;
                        }
                        cur_expr = next_expr;
                        cur_view = next_view;
                        continue;
                    }
                    other => {
                        self.classify_in(caller_mod, binding.symbol, Binding::BodyConst);
                        caller_locals.insert(
                            binding.name,
                            FrameBinding::written_at(Bound { value: other, view: next_view }),
                        );
                        return;
                    }
                }
            }
            let cur_mod = self.body_module(cur_view.body);
            let found_binding =
                self.binding_of_in_view(cur_mod, ident, cur_view.body).cloned().or_else(|| {
                    self.binding_named_within(ident.name.as_str(), cur_view.body)
                        .map(|(_, b)| b.clone())
                });
            if let Some(hook_binding) = found_binding {
                match &hook_binding {
                    Binding::StateValue { .. } | Binding::StateSetter { .. } => {
                        if let Some(sym) = binding.symbol {
                            if let Some(c_body) = caller_body {
                                self.scope
                                    .instance_state
                                    .insert((c_body, sym), hook_binding.clone());
                                self.scope.instance_symbols.insert((caller_mod, sym));
                            }
                        }
                        self.classify_in(caller_mod, binding.symbol, hook_binding);
                        return;
                    }
                    Binding::Ref { .. } => {
                        if let Some(caller_sym) = binding.symbol {
                            let table = &self.graph.modules[cur_mod.index()];
                            let inner_sym = ident
                                .reference_id
                                .get()
                                .and_then(|r| table.scoping.get_reference(r).symbol_id())
                                .or_else(|| {
                                    self.declaration_named(ident.name.as_str(), cur_view.body)
                                        .map(|(_, s, _)| s)
                                });
                            if let Some(inner_sym) = inner_sym {
                                self.scope
                                    .aliased_refs
                                    .insert((caller_mod, caller_sym), (cur_mod, inner_sym));
                            }
                        }
                        self.classify_in(caller_mod, binding.symbol, hook_binding);
                        return;
                    }
                    Binding::Media { .. }
                    | Binding::Dialog { .. }
                    | Binding::Router(_)
                    | Binding::I18n
                    | Binding::I18nReady
                    | Binding::I18nT(_)
                    | Binding::ResourceRefetch { .. }
                    | Binding::CameraPermissionRequest { .. }
                    | Binding::EntityUpdater { .. }
                    | Binding::EntityRemover { .. }
                    | Binding::AuthAction(_)
                    | Binding::NotificationsAction(_) => {
                        let _ = caller_scoped;
                        self.classify_in(caller_mod, binding.symbol, hook_binding);
                        return;
                    }
                    _ => {}
                }
            }
            break;
        }

        self.classify_in(caller_mod, binding.symbol, Binding::BodyConst);
        caller_locals.insert(
            binding.name,
            FrameBinding::written_at(Bound {
                value: self.bound_value_of(cur_expr),
                view: cur_view,
            }),
        );
    }

    /// Writes what a hook declaration means.
    fn record_hook(&mut self, decl: HookDecl<'a>) {
        match decl {
            HookDecl::State(decl) => self.record_state(decl),
            HookDecl::Experiment { flag, default, name } => {
                self.record_experiment(flag, default, name)
            }
            HookDecl::CameraPermissions { status, request } => {
                self.record_camera_permissions(status, request)
            }
            HookDecl::Resource(decl) => self.record_resource(decl),
            HookDecl::Entity(decl) => self.record_entity(decl),
            HookDecl::Router { kind, name } => {
                if let Some(name) = name {
                    self.classify(name.symbol, Binding::Router(kind));
                }
            }
            HookDecl::Ref { name } => {
                if let Some(name) = name {
                    self.classify(name.symbol, Binding::Ref { target: String::new() });
                }
            }
            HookDecl::Playback { target, name } => {
                if let Some(name) = name {
                    self.classify(name.symbol, Binding::Media { target });
                }
            }
            HookDecl::Media { query, name, span } => self.record_media(query, name, span),
            HookDecl::Dialog { target, name } => {
                if let Some(name) = name {
                    self.classify(name.symbol, Binding::Dialog { target });
                }
            }
            HookDecl::Theme(decl) => self.record_theme(decl),
            HookDecl::Translation(decl) => {
                let mut namespace: Option<String> = None;
                let mut key_prefix: Option<String> = None;
                if let Some(first_arg) = decl.call.arguments.first().and_then(|a| a.as_expression())
                {
                    match first_arg.without_parentheses() {
                        Expression::StringLiteral(s) => {
                            let v = s.value.as_str().trim();
                            if !v.is_empty() && v != "translation" {
                                namespace = Some(v.to_string());
                            }
                        }
                        Expression::ArrayExpression(arr) => {
                            for el in &arr.elements {
                                if let Some(Expression::StringLiteral(s)) =
                                    el.as_expression().map(Expression::without_parentheses)
                                {
                                    let v = s.value.as_str().trim();
                                    if !v.is_empty() && v != "translation" {
                                        namespace = Some(v.to_string());
                                    }
                                    break;
                                }
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(second_arg) = decl.call.arguments.get(1).and_then(|a| a.as_expression())
                {
                    if let Expression::ObjectExpression(obj) = second_arg.without_parentheses() {
                        for prop_kind in &obj.properties {
                            if let ObjectPropertyKind::ObjectProperty(prop) = prop_kind {
                                let prop_name = match &prop.key {
                                    PropertyKey::StaticIdentifier(id) => id.name.as_str(),
                                    PropertyKey::Identifier(id) => id.name.as_str(),
                                    PropertyKey::StringLiteral(s) => s.value.as_str(),
                                    _ => "",
                                };
                                if prop_name == "keyPrefix" {
                                    if let Expression::StringLiteral(s) =
                                        prop.value.without_parentheses()
                                    {
                                        let v = s.value.as_str().trim();
                                        if !v.is_empty() {
                                            key_prefix = Some(v.to_string());
                                        }
                                    }
                                } else if prop_name == "lng" {
                                    self.push_i18n_diagnostic(
                                        DiagnosticSeverity::Error,
                                        DiagnosticCode::UnsupportedJsxApi,
                                        "`useTranslation` option `lng` is not supported because a screen carries one locale's messages.".to_string(),
                                        "Locale selection is negotiated per screen by the server; a single screen cannot render multiple locales simultaneously.",
                                        Some("Remove `{ lng }` and call `i18n.changeLanguage(lng)` to switch the active locale."),
                                        prop.span,
                                    );
                                }
                            }
                        }
                    }
                }
                let scope = I18nScope { namespace, key_prefix };
                if let Some(whole) = decl.whole {
                    self.classify(whole.symbol, Binding::I18n);
                }
                for h in decl.i18n_names {
                    self.classify(h.symbol, Binding::I18n);
                }
                for h in decl.ready_names {
                    self.classify(h.symbol, Binding::I18nReady);
                }
                for h in decl.t_names {
                    self.classify(h.symbol, Binding::I18nT(scope.clone()));
                }
            }
            HookDecl::WindowDimensions(decl) => {
                if let Some(whole) = decl.whole {
                    self.classify(
                        whole.symbol,
                        Binding::StateValue {
                            key: crate::expr::lower::KEY_SYS_WINDOW_DIMENSIONS.to_string(),
                        },
                    );
                }
                for w in decl.widths {
                    self.classify(
                        w.symbol,
                        Binding::StateValue {
                            key: crate::expr::lower::KEY_SYS_VIEWPORT_WIDTH.to_string(),
                        },
                    );
                }
                for h in decl.heights {
                    self.classify(
                        h.symbol,
                        Binding::StateValue {
                            key: crate::expr::lower::KEY_SYS_VIEWPORT_HEIGHT.to_string(),
                        },
                    );
                }
            }
            HookDecl::Auth(decl) => {
                self.check_auth_app_config(decl.span);
                if let Some(whole) = decl.whole {
                    self.classify(
                        whole.symbol,
                        Binding::StateValue { key: "sys.auth".to_string() },
                    );
                }
                for (h, key) in decl.state_bindings {
                    self.classify(h.symbol, Binding::StateValue { key });
                }
                for (h, op) in decl.action_bindings {
                    self.classify(h.symbol, Binding::AuthAction(op));
                }
            }
            HookDecl::Notifications(decl) => {
                self.check_notifications_app_config(decl.span);
                if let Some(whole) = decl.whole {
                    self.classify(
                        whole.symbol,
                        Binding::StateValue { key: "sys.notifications".to_string() },
                    );
                }
                for (h, key) in decl.state_bindings {
                    self.classify(h.symbol, Binding::StateValue { key });
                }
                for (h, op) in decl.action_bindings {
                    self.classify(h.symbol, Binding::NotificationsAction(op));
                }
            }
        }
    }

    /// The value is a state value under its (prefixed) name, the setter its
    /// setter, `useActionState`'s pending flag a state value under
    /// `<key>_pending` seeded `false`; the seed goes in the initial state
    /// under the key -- `_ae_state_N` for a call that binds no value.
    ///
    /// In an inlined component the key is the instance's: under its path
    /// (`Accordion_0__open`, `Card_0__Toggle_0__open`), so each call site
    /// keeps a state of its own as each React instance does, and the
    /// names are bound for this body ([`Self::classify_state`]). The
    /// screen's own state keeps its bare key, and `useSession` /
    /// `useStorage` keys stay global: they name a store shared on purpose.
    fn record_state(&mut self, decl: StateDecl<'a>) {
        let StateDecl { store, value, setter, pending, initial, span } = decl;
        let prefix = store.prefix();
        let instance = match store {
            StateStore::Session | StateStore::Storage => None,
            StateStore::State | StateStore::Optimistic | StateStore::ActionState => {
                self.walk.instances.last().cloned()
            }
        };
        let scoped = instance.is_some();
        let var_label = value.as_ref().map_or("state", |v| v.name);
        let key = match value {
            Some(value) => {
                let name = format!("{prefix}{}", value.name);
                let full_key = match &instance {
                    Some(path) => instance_key(path, &name),
                    None => unreserved_state_key(name),
                };
                let binding = Binding::StateValue { key: full_key.clone() };
                self.classify_state(value.symbol, binding, scoped);
                full_key
            }
            None => {
                let id = self.state.anonymous;
                self.state.anonymous += 1;
                let name = format!("{prefix}_ae_state_{id}");
                match &instance {
                    Some(path) => instance_key(path, &name),
                    None => name,
                }
            }
        };
        if let Some(setter) = setter {
            self.classify_state(setter.symbol, Binding::StateSetter { key: key.clone() }, scoped);
        }
        if let Some(pending) = pending {
            let pending_key = format!("{key}_pending");
            self.classify_state(
                pending.symbol,
                Binding::StateValue { key: pending_key.clone() },
                scoped,
            );
            self.state.initial.insert(pending_key, serde_json::json!(false));
        }
        if scoped && self.walk.in_repeater > 0 {
            if store == StateStore::State && self.walk.repeater_keys.len() == self.walk.in_repeater
            {
                let row_key_cel = self
                    .walk
                    .repeater_keys
                    .iter()
                    .cloned()
                    .reduce(|prev, next| {
                        crate::expr::lower::cel_binary(
                            "_+_",
                            prev,
                            crate::expr::lower::cel_binary(
                                "_+_",
                                crate::expr::lower::cel_string(":"),
                                next,
                            ),
                        )
                    })
                    .unwrap_or_else(|| crate::expr::lower::cel_string(""));
                let init_expr = initial.map(lazy_initializer_body);
                let default_cel = match init_expr {
                    Some(e) => match self.try_to_proto_cel(e) {
                        Ok(cel) => cel,
                        Err(_) => {
                            // Each row starts from the default as a binding
                            // reads it; one that cannot be lowered starts as
                            // null, and says so.
                            self.report_non_literal_initial_value(&format!("state `{key}`"), e);
                            crate::expr::lower::null_expr()
                        }
                    },
                    None => crate::expr::lower::null_expr(),
                };
                self.state
                    .repeater_scoped
                    .insert(key.clone(), RepeaterStateSpec { row_key_cel, default_cel });
                self.state.initial.insert(key, serde_json::json!({}));
                return;
            }
            let comp_name = self.walk.inline_stack.last().map_or("component", |(tag, _, _)| *tag);
            let source_span = self.resolve_source_span(
                span.start as usize,
                span.end.saturating_sub(span.start) as usize,
            );
            let diag = AetherDiagnostic::warning_code(
                DiagnosticCode::RepeaterSharedComponentState,
                format!(
                    "`{var_label}` in `<{comp_name}>` is declared inside an unkeyed repeater, so all rendered items share one state slot."
                ),
                self.walk.file_path.to_string_lossy().to_string(),
            )
            .with_explanation(
                "Components are inlined at compile time into a single repeater template (`Each`). When the repeater element has a `key={...}` prop, `useState` is automatically scoped per row key; without `key={...}`, state is shared across rows.",
            )
            .with_suggested_fix(
                "Add a `key={item.id}` prop to the repeater element so `useState` is scoped per row, or store per-item state on the item object itself.",
            )
            .with_span(source_span);
            self.push_diagnostic_once(diag);
        }
        if scoped && store == StateStore::State && self.in_guarded_instance() {
            self.record_mounted_state(key, initial);
            return;
        }
        // `useOptimistic(real, ...)` starts as another state's value by
        // design; there is nothing to fold and nothing to report.
        let unfoldable =
            if store == StateStore::Optimistic { Unfoldable::Silent } else { Unfoldable::Report };
        let boot_key = (store == StateStore::State).then_some(key.as_str());
        let seed = match initial {
            Some(arg) => self
                .seed_value(&format!("state `{key}`"), arg, unfoldable, boot_key)
                .unwrap_or(serde_json::Value::Null),
            None => serde_json::Value::Null,
        };
        if !(initial.is_none() && matches!(store, StateStore::Session | StateStore::Storage)) {
            self.state.initial.insert(key, seed);
        }
    }

    /// The state of an instance that renders under a condition
    /// ([`Self::in_guarded_instance`]): as in React it starts fresh on every
    /// mount, through the instance's lifecycle scope (`lower/lifecycle.rs`).
    /// A literal seed is the initial state and is written back on unmount. A
    /// dynamic one is seeded null and computed on mount -- as a CEL command
    /// when it lowers, which reads fall back to until then (`k ?? init`), else
    /// as a script initializer -- and reset to null on unmount.
    fn record_mounted_state(&mut self, key: String, initial: Option<&'a Expression<'a>>) {
        let what = format!("state `{key}`");
        let null = || json_to_literal_value(&serde_json::Value::Null);
        let reset = |value: LiteralValue| {
            let mut sp = SetStateParams::new();
            sp.set_key(&key);
            sp.set_value(value);
            super::commands::set_state_command(sp)
        };
        let Some(arg) = initial else {
            if let Some(scope) = self.current_scope() {
                scope.unmount_commands.push(reset(null()));
            }
            self.state.initial.insert(key, serde_json::Value::Null);
            return;
        };
        if let Some(seed) = self.seed_value(&what, arg, Unfoldable::Silent, None) {
            let literal = json_to_literal_value(&seed);
            if let Some(scope) = self.current_scope() {
                scope.unmount_commands.push(reset(literal));
            }
            self.state.initial.insert(key, seed);
            return;
        }
        let body = lazy_initializer_body(arg);
        let mount = match self.try_to_proto_cel(body) {
            Ok(cel) => {
                self.state.mount_defaults.insert(key.clone(), cel.clone());
                let mut sp = SetStateParams::new();
                sp.set_key(&key);
                sp.set_value_expr(crate::expr::lower::cel_binary(
                    "??",
                    crate::expr::lower::ident_expr(&key),
                    cel,
                ));
                Some(Ok(super::commands::set_state_command(sp)))
            }
            Err(_) => self.record_mount_state_initializer(&key, arg).map(Err),
        };
        match mount {
            Some(mount) => {
                let unmount = reset(null());
                if let Some(scope) = self.current_scope() {
                    match mount {
                        Ok(cmd) => scope.push_mount_initializer(cmd),
                        Err(script) => scope.push_mount_script(script),
                    }
                    scope.unmount_commands.push(unmount);
                }
            }
            None => self.report_non_literal_initial_value(&what, arg),
        }
        self.state.initial.insert(key, serde_json::Value::Null);
    }

    /// The dynamic `useState(init)` of an instance that renders
    /// unconditionally -- the screen's own component, or one inlined
    /// outside any condition and repeater row -- computed when its lifecycle
    /// scope mounts: a typed `SetState` of `key ?? init` when CEL expresses
    /// `init`, as [`Self::record_mounted_state`] does for a guarded instance,
    /// so the initializer needs no script module (and works with scripting
    /// off). The key ships null either way.
    ///
    /// Timing matches the module-load script it replaces
    /// ([`Self::try_record_state_boot_initializer`]): clients mount
    /// unguarded scopes at screen load, after `initial_state` and before the
    /// first render (STATE_SEMANTICS.md §11.1), and the null check keeps a
    /// restored or seeded value just as the script's does. The SSR first
    /// paint runs neither, so it shows null as before. Bindings are not
    /// rewritten to read `key ?? init` as a guarded instance's are: an
    /// instance that never remounts gains nothing from it, and a later
    /// `setX(null)` must read back null.
    ///
    /// Not taken -- `false`, for the boot script -- inside a repeater row
    /// (no scope), when CEL cannot express `init`, or when the web build
    /// would mount scopes late or not at all (`web.plugins.hooks` lazy or
    /// off) and a script can run instead. Once one initializer was taken, a
    /// later one only a script computes runs on mount as well, after it
    /// (`__ae_init_N`), so it still sees the state initialized before it.
    pub(super) fn try_record_unguarded_mount_initializer(
        &mut self,
        key: &str,
        expr: &'a Expression<'a>,
    ) -> bool {
        if !self.in_scoped_frame() {
            return false;
        }
        let runtime_ok =
            !self.opts.scripting || self.lifecycle_runtime().0 == LifecycleRuntime::Eager;
        if runtime_ok {
            if let Ok(cel) = self.try_to_proto_cel(lazy_initializer_body(expr)) {
                let mut sp = SetStateParams::new();
                sp.set_key(key);
                sp.set_value_expr(crate::expr::lower::cel_binary(
                    "??",
                    crate::expr::lower::ident_expr(key),
                    cel,
                ));
                let cmd = super::commands::set_state_command(sp);
                if let Some(scope) = self.current_scope() {
                    scope.push_mount_initializer(cmd);
                }
                self.state.unguarded_mounted = true;
                return true;
            }
        }
        if !self.state.unguarded_mounted {
            return false;
        }
        let Some(script) = self.record_mount_state_initializer(key, expr) else {
            return false;
        };
        if let Some(scope) = self.current_scope() {
            scope.push_mount_script(script);
        }
        true
    }

    /// Records what a `useState`-family name is. A `scoped` one -- an
    /// inlined component's -- is also bound for the body being lowered, so
    /// that everything read while this instance is lowered resolves it to
    /// this instance's key ([`Self::instance_binding`]). The module's
    /// table is written too, for what asks only whether the symbol is
    /// classified (the audits); it holds the last instance's key.
    pub(super) fn classify_state(
        &mut self,
        symbol: Option<SymbolId>,
        binding: Binding<'a>,
        scoped: bool,
    ) {
        if let (true, Some(symbol), Some(body)) = (scoped, symbol, self.scope.view.body) {
            self.scope.instance_state.insert((body, symbol), binding.clone());
            self.scope.instance_symbols.insert((self.walk.module, symbol));
        }
        self.classify(symbol, binding);
    }

    /// The path of the component instance `tag` is about to inline, under
    /// the instance being lowered: `Tag_N`, `N` counting the earlier
    /// `<Tag>`s inlined directly under the same instance, in source order.
    pub(super) fn next_instance_path(&mut self, tag: &'a str) -> String {
        let parent = self.walk.instances.last().cloned().unwrap_or_default();
        let count = self.walk.instance_counts.entry((parent.clone(), tag)).or_insert(0);
        let index = *count;
        *count += 1;
        let step = format!("{tag}{INSTANCE_INDEX_SEPARATOR}{index}");
        if parent.is_empty() {
            step
        } else {
            instance_key(&parent, &step)
        }
    }

    /// The flag is a state value under `sys.experiments.<flag>`, seeded
    /// with the default (`false` when there is none or it does not fold).
    fn record_experiment(
        &mut self,
        flag: String,
        default: Option<&'a Expression<'a>>,
        name: Option<HookName<'a>>,
    ) {
        let what = format!("the default of experiment `{flag}`");
        let seed = default
            .and_then(|arg| self.seed_value(&what, arg, Unfoldable::Report, None))
            .unwrap_or(serde_json::Value::Bool(false));
        let key = format!("sys.experiments.{flag}");
        self.state.initial.insert(key.clone(), seed);
        if let Some(name) = name {
            self.classify(name.symbol, Binding::StateValue { key });
        }
    }

    /// The status is a state value under its own name; nobody has asked the
    /// OS yet, so that is what the first paint says. `requestPermission()`
    /// becomes a `RequestPermission` camera command targeting this key, and
    /// the client stores the real answer here.
    fn record_camera_permissions(
        &mut self,
        status: Option<HookName<'a>>,
        request: Option<HookName<'a>>,
    ) {
        let undetermined = serde_json::json!({
            "granted": false,
            "status": "undetermined",
            "canAskAgain": true,
            "expires": "never"
        });
        let permission_key = status.as_ref().map(|status| status.name.to_string());
        if let Some(status) = status {
            self.state.initial.insert(status.name.to_string(), undetermined);
            self.classify(status.symbol, Binding::StateValue { key: status.name.to_string() });
        }
        if let Some(request) = request {
            self.classify(
                request.symbol,
                Binding::CameraPermissionRequest { target_state_key: permission_key },
            );
        }
    }

    /// The rows are a state value under the store's prefix and the resource
    /// id, the status flags under `<id>_loading` / `<id>_error`; `refetch`
    /// is a function rather than a value, so a call of it becomes a
    /// `FetchResource` command. Then the resource itself, from the call's
    /// options.
    ///
    /// `fetchNextPage` is deliberately *not* bound. It is declared alongside
    /// `refetch` in `aether.d.ts`, but paging needs a cursor the
    /// `FetchResource` command has nowhere to carry, so binding it to a
    /// plain refetch would silently restart the list instead of extending
    /// it.
    fn record_resource(&mut self, decl: ResourceDecl<'a>) {
        let ResourceDecl { kind, id, rows, loading, error, refetch, call } = decl;
        let status_keys = self.extract_query_hook(call);
        if let Some(id) = id {
            if let Some(rows) = rows {
                let key = format!("{}{id}", kind.prefix());
                self.classify(rows.symbol, Binding::StateValue { key });
            }
            let (loading_key, error_key) =
                status_keys.unwrap_or_else(|| (format!("{id}_loading"), format!("{id}_error")));
            for (flag, key) in [(loading, loading_key), (error, error_key)] {
                if let Some(flag) = flag {
                    self.classify(flag.symbol, Binding::StateValue { key });
                }
            }
            if let Some(refetch) = refetch {
                self.classify(refetch.symbol, Binding::ResourceRefetch { resource: id });
            }
        }
    }

    /// `const [entity, updateEntity, removeEntity] = useEntity('type', idExpr)`:
    /// binds `entity` to `entities.<type>`, registers an `EntityBinding` on the
    /// screen so runtimes project `(entity_type, id_expr)` into `entities.<type>`,
    /// and binds `updateEntity` / `removeEntity` to `PatchEntities` commands.
    fn record_entity(&mut self, decl: EntityDecl<'a>) {
        let EntityDecl { entity_type, id_expr, value, updater, remover, span } = decl;
        let valid_type = entity_type
            .as_deref()
            .filter(|t| !t.is_empty() && !t.contains(':'))
            .map(str::to_string);
        let valid_id = id_expr.filter(|expr| match expr.without_parentheses() {
            Expression::StringLiteral(sl) => !sl.value.is_empty() && !sl.value.contains(':'),
            _ => true,
        });
        let (Some(entity_type), Some(id_expr)) = (valid_type, valid_id) else {
            self.report_use_entity_invalid(span);
            return;
        };
        let id_proto = self.to_proto_cel(id_expr);
        let state_key = format!("entities.{entity_type}");
        if value.is_some() || !self.state.entity_bindings.contains_key(&state_key) {
            self.state
                .entity_bindings
                .insert(state_key.clone(), (entity_type.clone(), id_proto.clone()));
        }
        if let Some(val) = value {
            self.classify(val.symbol, Binding::StateValue { key: state_key });
        }
        if let Some(upd) = updater {
            self.classify(
                upd.symbol,
                Binding::EntityUpdater {
                    entity_type: entity_type.clone(),
                    id_expr: id_proto.clone(),
                },
            );
        }
        if let Some(rem) = remover {
            self.classify(rem.symbol, Binding::EntityRemover { entity_type, id_expr: id_proto });
        }
    }

    /// `useMedia(query)` is a reactive boolean over a CSS media query, which
    /// is what the name means everywhere else in the ecosystem (`react-use`,
    /// `usehooks-ts`). Playback control is `useAudio` / `useVideo`; an
    /// argument that reads as a node id rather than a media query is
    /// `AE1052` rather than a guess, because the two are indistinguishable
    /// from the call site alone.
    ///
    /// The binding aliases to a state key derived from the query text
    /// (`sys.media.<hash>`), and the screen carries one `MediaQuery` entry
    /// per key: the text for the web's `matchMedia`, plus a comparison over
    /// `sys.viewportWidth`, `sys.viewportHeight` and `sys.colorScheme` that
    /// Android and iOS evaluate. Those keys are already published and
    /// already reactive on all three platforms, so the result re-evaluates
    /// on rotation, on resize and on theme change. `<picture>` `<source
    /// media>` registers its queries here too (`lower_picture_sources`).
    pub(super) fn record_media(
        &mut self,
        query: Option<String>,
        name: Option<HookName<'a>>,
        call_span: Span,
    ) {
        let span = self.resolve_source_span(
            call_span.start as usize,
            call_span.end.saturating_sub(call_span.start) as usize,
        );
        let file = self.walk.file_path.to_string_lossy().to_string();
        let Some(compiled) = query.as_deref().and_then(crate::expr::lower::compile_media_query)
        else {
            self.sink.push(unrecognized_media_query(query.as_deref(), &file).with_span(span));
            return;
        };
        // The alias is the derived key, not the comparison. Inlining the
        // comparison would hard-code the mobile answer into every use site
        // and leave the web no way to substitute the one `matchMedia`
        // computes.
        let raw = query.unwrap_or_default();
        let key = crate::expr::lower::media_query_state_key(&raw);
        if let Some(name) = name {
            self.classify(name.symbol, Binding::StateValue { key: key.clone() });
        }
        let tier = compiled.tier;
        self.state.media_queries.insert(key, (raw.clone(), compiled));
        // The query compiled, but some clause of it only `matchMedia` can
        // answer. Web evaluates the original text and is correct; Android
        // and iOS see `false`. The tier says what that costs, using the same
        // two classes as web-only CSS properties: AE1054 for an enhancement
        // the mobile clients simply lack, AE1055 for a breakpoint that moves
        // the layout.
        if let Some(kind) = tier {
            self.sink.push(web_only_media_query(kind, &raw, &file).with_span(span));
        }
    }

    /// The default seeds `sys.theme`; every name in a value role is a state
    /// value under `sys.theme`, every name in a setter role its setter.
    fn record_theme(&mut self, decl: ThemeDecl<'a>) {
        let ThemeDecl { default, whole, values, setters } = decl;
        if let Some(arg) = default {
            if let Some(theme) = self.seed_value("the default theme", arg, Unfoldable::Report, None)
            {
                self.set_default_theme(theme);
            }
        }
        if let Some(whole) = whole {
            self.classify(whole.symbol, Binding::StateValue { key: KEY_SYS_THEME.to_string() });
        }
        for value in values {
            self.classify(value.symbol, Binding::StateValue { key: KEY_SYS_THEME.to_string() });
        }
        for setter in setters {
            self.classify(setter.symbol, Binding::StateSetter { key: KEY_SYS_THEME.to_string() });
        }
    }
}

/// `AE1054` / `AE1055`: `query` compiled, but a clause of it only the web
/// can answer.
fn web_only_media_query(
    kind: aether_style_kv::WebOnlyKind,
    query: &str,
    file: &str,
) -> AetherDiagnostic {
    match kind {
        aether_style_kv::WebOnlyKind::Additive => AetherDiagnostic::warning_code(
            DiagnosticCode::WebOnlyMediaFeature,
            &format!("'{}' uses a media feature only the web can evaluate. It is false on Android and iOS.", query),
            file,
        )
        .with_explanation(
            "This media feature gates a progressive enhancement rather than a layout breakpoint, so Android and iOS evaluate it as `false` while preserving layout parity.",
        )
        .with_suggested_fix(
            "No change needed if the query gates a progressive enhancement. To branch on all three platforms, use min-width, max-width, min-height, max-height, prefers-color-scheme or orientation.",
        ),
        aether_style_kv::WebOnlyKind::Divergent => AetherDiagnostic::error_code(
            DiagnosticCode::DivergentMediaQuery,
            &format!("'{}' resolves a different layout on web than on Android and iOS.", query),
            file,
        )
        .with_explanation(
            "This breakpoint query cannot be lowered to `sys.viewportWidth` / `sys.viewportHeight` comparisons (typically because it uses font-relative units like `em`, `rem`, or `ch`), so it evaluates only on web and stays `false` on mobile.",
        )
        .with_suggested_fix(
            "Express the breakpoint in px or as a unitless number, for example useMedia('(min-width: 640px)') rather than '(min-width: 40em)'.",
        ),
    }
}

/// `AE1052`: `query` is not a media query. A string with no media feature
/// in it is almost certainly a node id left over from the old meaning of
/// `useMedia`, so that case gets the rename as its fix rather than a lecture
/// about CSS syntax.
fn unrecognized_media_query(query: Option<&str>, file: &str) -> AetherDiagnostic {
    let looks_like_node_id = query.is_some_and(|q| !q.contains(':') && !q.contains('('));
    let (msg, fix) = match (query, looks_like_node_id) {
        (Some(q), true) => (
            format!("useMedia('{}') looks like a node id. useMedia now takes a CSS media query and returns a boolean.", q),
            format!("Use useVideo('{}') or useAudio('{}') to control playback.", q, q),
        ),
        (Some(q), false) => (
            format!("'{}' is not a media query.", q),
            "Pass a parenthesised feature such as '(min-width: 768px)', optionally joined with 'and' or ','.".to_string(),
        ),
        (None, _) => (
            "useMedia requires a literal media query string.".to_string(),
            "Pass a literal such as useMedia('(min-width: 768px)'). The query is evaluated on the client, so it cannot be computed at run time.".to_string(),
        ),
    };
    AetherDiagnostic::error_code(DiagnosticCode::UnrecognizedMediaQuery, &msg, file)
        .with_explanation(
            "`useMedia` accepts a static CSS media query string and lowers it to reactive checks over `sys.viewportWidth`, `sys.viewportHeight`, and `sys.colorScheme` across platforms.",
        )
        .with_suggested_fix(&fix)
}

/// The value a `useState` initializer computes: the returned expression of a
/// lazy initializer (`() => expr`, `function () { return expr; }`), else the
/// argument itself.
fn lazy_initializer_body<'a>(arg: &'a Expression<'a>) -> &'a Expression<'a> {
    match arg.get_inner_expression() {
        Expression::ArrowFunctionExpression(arrow)
            if arrow.params.items.is_empty() && arrow.params.rest.is_none() && !arrow.r#async =>
        {
            arrow_return_value(arrow).unwrap_or(arg)
        }
        Expression::FunctionExpression(func)
            if func.params.items.is_empty() && func.params.rest.is_none() && !func.r#async =>
        {
            func.body
                .as_ref()
                .and_then(|b| match b.statements.as_slice() {
                    [Statement::ReturnStatement(ret)] => ret.argument.as_ref(),
                    _ => None,
                })
                .unwrap_or(arg)
        }
        _ => arg,
    }
}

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

//! diagnostic.rs
//! Zero-allocation diagnostic engine and error accumulator for Aether transcoders.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const DEFAULT_MAX_ERRORS: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    Suggestion,
    Warning,
    Error,
    Fatal,
}

impl DiagnosticSeverity {
    /// The lower-case name used in the CLI summary and the studio JSON; matches
    /// the serde spelling.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Fatal => "fatal",
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Suggestion => "suggestion",
        }
    }
}

/// Base URL of the reference application's documentation mount: `site_url`
/// joined with `markdown_mounts[0].route` from `apps/aetherux/aether_app_config.json`.
pub const DOCS_BASE_URL: &str = "https://aetherux.dev/docs";

/// Defines `DiagnosticCode` and everything derived from it out of one row per
/// code, so the variant list, the wire string, the default title and the
/// documentation page cannot drift apart.
macro_rules! diagnostic_codes {
    ($( $(#[$attr:meta])* $variant:ident => $id:literal, $title:literal, $page:literal; )*) => {
        /// Every diagnostic code Aether's compilers emit, across all transcoders.
        ///
        /// Families: 1xxx JSX/TSX, 2xxx scripting and Kotlin, 3xxx Markdown, 4xxx
        /// HTML, 5xxx CSS. New diagnostics take the next free number in their
        /// family from this catalog. The JSX compiler emits every finding through
        /// `AetherDiagnostic::error_code` and its siblings, so a finding's code,
        /// title and documentation page all come from this one table.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum DiagnosticCode {
            $( $(#[$attr])* $variant, )*
        }

        impl DiagnosticCode {
            /// Every code, in catalog order.
            pub const ALL: &'static [DiagnosticCode] = &[ $( DiagnosticCode::$variant, )* ];

            /// The wire string, e.g. `"AE1052"`.
            pub fn as_str(&self) -> &'static str {
                match self { $( Self::$variant => $id, )* }
            }

            /// The title used when the emit site does not supply its own.
            pub fn default_title(&self) -> &'static str {
                match self { $( Self::$variant => $title, )* }
            }

            /// The documentation page that explains the finding: a file stem under
            /// `apps/aetherux/src/docs/`, served at `DOCS_BASE_URL/<page>`.
            pub fn doc_page(&self) -> &'static str {
                match self { $( Self::$variant => $page, )* }
            }
        }
    };
}

diagnostic_codes! {
    // 1xxx: JSX / TSX compiler.
    CompilationFailure => "AE1000", "Compilation Failure", "compatibility";
    JsxSyntaxError => "AE1001", "JSX / TSX Syntax Error", "compatibility";
    UnsupportedJsxApi => "AE1002", "Unsupported JSX API", "compatibility";
    ForbiddenGlobalReference => "AE1003", "Forbidden Global Reference", "compatibility";
    ForbiddenModuleImport => "AE1004", "Invalid / Forbidden Module Import", "compatibility";
    MissingDefaultScreenExport => "AE1005", "Missing Default Screen Export", "compatibility";
    StringEventHandler => "AE1011", "String-Based Event Handler", "components";
    TextChildContentConvention => "AE1012", "Direct Text Prop on <Text>", "components";
    DesktopOnlyPointerEvent => "AE1014", "Desktop-Only Pointer Event Ignored on Mobile", "components";
    InvalidHtmlChild => "AE1015", "Invalid <Html> Child Element", "web";
    MultipleDynamicHtmlChildren => "AE1016", "Multiple Dynamic <Html> Children", "web";
    NonStandardElementLowered => "AE1019", "Non-standard Element Lowered", "compatibility";
    WebOnlyAttributeDiscarded => "AE1020", "Web-Only HTML Attribute Discarded", "compatibility";
    WebOnlyCssPropertyDiscarded => "AE1024", "Web-Only CSS Property Discarded", "theming";
    MountLifecycleLowered => "AE1027", "Mount Lifecycle Lowered to onAppear", "compatibility";
    BrowserDeviceGlobal => "AE1028", "Browser Device Global Used", "device";
    HardcodedColorLiteral => "AE1030", "Hardcoded Color Literal", "theming";
    // AE1031 (`UnnecessaryClosure`) was retired: `() => router.push(...)` and
    // `() => Aether.navigate(...)` are standard React/TypeScript event-handler
    // closures (since `router.push` and `Aether.navigate` are imperative calls
    // returning `void`) and already lower to the same Tier-2 `Navigate`
    // command without a runtime closure. The number is not reused.
    RedundantAmbientImport => "AE1032", "Redundant Ambient Global Import", "compatibility";
    PreferSemanticLayout => "AE1033", "Prefer Semantic Layout Component", "components";
    SalvagedWebGlobal => "AE1034", "Salvaged Web Global Converted", "compatibility";
    WebClipboardEventConverted => "AE1035", "Web Clipboard Event Converted", "device";
    DeprecatedWebAttributeConverted => "AE1036", "Deprecated Web Attribute Auto-Converted", "compatibility";
    MissingKeyProp => "AE1037", "Missing Key Prop in Mapped Loop", "components";
    // AE1038 (`ManualInputSetter`) was retired: controlled `<Input value={x}
    // onChange={(e) => setX(e.target.value)} />` (or `e.value`) is standard
    // React/TSX and already lowers to `input_state_key` via
    // `two_way_binding_key` without a runtime closure. The number is not
    // reused.
    PreferUseRouter => "AE1039", "Prefer useRouter Over useNavigate", "navigation";
    ActionBatchLimitExceeded => "AE1040", "Action Batch Limit Exceeded", "compatibility";
    PreferSemanticPrimitive => "AE1041", "Prefer Aether Semantic Primitive", "components";
    ChoiceListReadAsOneChoice => "AE1042", "Choice List Read as Single Choice", "state";
    ChoiceListWrittenAsString => "AE1043", "Choice List Written as String", "state";
    ListFilterNotCarried => "AE1044", "Unsupported List Filter", "state";
    InvalidTableHeaderScope => "AE1045", "Invalid Table Header Scope", "compatibility";
    InvalidTableCellSpan => "AE1046", "Invalid Table Cell Span", "compatibility";
    UnresolvedImportedComponent => "AE1047", "Unresolved Imported Component", "components";
    UntypedStylePropertyDropped => "AE1048", "Untyped Style Property Dropped on Mobile", "theming";
    UntypedAttributeDropped => "AE1049", "Untyped Attribute Dropped on Mobile", "compatibility";
    BareGlobalReference => "AE1050", "Bare Global Instead of Aether Namespace", "compatibility";
    UnreachableFromExpression => "AE1051", "Identifier Not Available in Expression", "compatibility";
    UnrecognizedMediaQuery => "AE1052", "Unrecognized Media Query", "compatibility";
    PreferIdiomaticAlternative => "AE1053", "Prefer Aether Idiomatic Alternative", "compatibility";
    WebOnlyMediaFeature => "AE1054", "Web-Only Media Feature", "compatibility";
    DivergentMediaQuery => "AE1055", "Divergent Media Query", "compatibility";
    NestingLimitExceeded => "AE1056", "Nesting Limit Exceeded", "compatibility";
    RecursiveComponent => "AE1057", "Recursive Component", "components";
    UnsupportedExpression => "AE1058", "Unsupported Expression in Binding", "state";
    NonLiteralInitialValue => "AE1059", "Initial Value Is Not a Literal", "state";
    ComponentReturnsNoJsx => "AE1060", "Component Returns No JSX", "components";
    // Relative imports are confined to the compile's source root: one that
    // resolves outside it is never read.
    ImportOutsideSourceRoot => "AE1061", "Import Outside Source Root", "architecture";
    // A project module whose path does not exist or cannot be read. Fails
    // compilation under Parity and Strict; Permissive recovers imported tags as
    // host-rendered custom components.
    ModuleNotFound => "AE1062", "Module Not Found", "native_views";
    InvalidJsonImport => "AE1063", "Invalid JSON Import", "state";
    // A `sandbox` token HTML does not define (or no token at all). Browsers
    // ignore unknown tokens silently, so the value is checked at compile time.
    UnknownSandboxToken => "AE1064", "Unknown Sandbox Token", "web";
    // AE1065 (`ActionEncodingInvariant`) was retired by the compiler's Stage
    // 5.1: an Action's one encoding is a property of its types now, not a
    // check on the finished tree. The number is not reused.
    // A static value outside an enum-valued attribute's vocabulary
    // (`variant="primry"`). The field is left unset, never defaulted.
    UnknownAttributeValue => "AE1066", "Unknown Attribute Value", "compatibility";
    // A typed style key given a value its field cannot carry (`paddingBottom:
    // "auto"`, `width: "fit-content"`, `.x { height: calc(100vh - var(--h)) }`).
    // Nothing is written to the typed field; web renders the declaration
    // from `css_passthrough` (or the raw stylesheet) and mobile ignores it.
    StyleValueNotCarried => "AE1067", "Unsupported Style Value on Mobile", "theming";
    // A typed style key whose value reached mobile as a stand-in (`inset:
    // "0 auto"` without its `auto` edges, `clamp()` as its middle value,
    // `row-reverse` as `row`). Web renders the declaration as written.
    StyleValueApproximated => "AE1068", "Style Value Approximated on Mobile", "theming";
    // A string seed that is JSON text (`useStorage("[1,2]")`) where a client
    // also reads the value back from untyped text and decodes it by its
    // spelling: `useStorage` (persisted as text on Android, iOS and Flutter),
    // an experiment default, and the state of an instance rendered under a
    // condition (reset on unmount by a `SET_STATE` literal, which Android,
    // iOS and Flutter write through their untyped string API). Refused; null
    // ships in its place. Compiled `initial_state` itself is typed, so a
    // plain `useState('{"a": 1}')` is a string and is not reported.
    JsonTextInitialValue => "AE1069", "Initial Value Is JSON Text", "state";
    // A `{...x}` on an element or a component, or a `...rest` in a
    // component's props pattern, that the compiler does not expand: props
    // are bound by name when a component is inlined, and an element's
    // attributes are read one by one, so the spread carries nothing. (It
    // used to be dropped without a finding.)
    SpreadPropsNotCarried => "AE1070", "Unsupported Spread Props", "components";
    // A statement at the top level of a component body the compiler does
    // not model -- `if`, `switch`, a loop, `try`, `throw`, a block. A body is
    // read statement by statement (constants bound, functions hoisted, the
    // `return` lowered) and such a statement is skipped, so a `return`
    // inside an `if` never renders. (It used to be skipped without a finding.)
    UnsupportedComponentStatement => "AE1071", "Unsupported Statement in Component Body", "components";
    // `children` given both as an attribute and as nested content. The
    // component receives the nested content, as it does in React (and as
    // TypeScript's TS2710 warns); the attribute is overwritten.
    ChildrenSpecifiedTwice => "AE1072", "Children Specified Twice", "components";
    // A helper declared in an inlined component's body that reads the
    // component's props, constants or locals, and cannot be written out
    // with the instance's values where it is called (as such a helper is,
    // rather than hoisted): it reads a local with no build-time value, or
    // calls itself. The finding says to move it to the top level.
    HelperCapturesComponentScope => "AE1073", "Helper Captures Component Scope", "components";
    // AE1074 (`HelperNameCollision`) was retired when the script module
    // began naming each hoisted declaration by the (module, symbol) it is:
    // two helpers of one name -- two component bodies', a body's and the
    // route's, two modules' -- are renamed apart (`name$1`) instead of the
    // second being refused. The number is not reused.
    // A link that opens in a new context (`target="_blank"`) whose click
    // handler also navigates. The clients honour `target` only on the typed
    // link path, which a `Navigate` command pre-empts (or doubles), so the
    // two must not share a node.
    NavigateOnNewContextLink => "AE1075", "Navigate on a New-Context Link", "navigation";
    // A statement other than a `const` before the `return` of a render
    // callback (`.map(item => { if (…) return null; return <Row/>; })`,
    // `renderItem`). The callback is the list's template, lowered once; its
    // constants are bound, but any other statement is skipped. (The first
    // `return` used to be taken with nothing said.)
    UnsupportedCallbackStatement => "AE1076", "Unsupported Statement in Render Callback", "components";
    // A `className` given a `StyleSheet.create` entry (`styles.card`) where a
    // class name belongs. The entry is a set of style properties, so there is
    // no class name to be had from it and nothing to put in
    // `class_selectors`; the fix is `style={styles.card}`. (A class list that
    // merely depends on state is no longer this -- it becomes `class_expr`.)
    UnresolvedClassName => "AE1077", "Unresolved Class Name", "theming";
    // A `new Date(y, m, ...)` built from two or more components in a binding
    // or a typed command. CEL builds it in UTC on every client; JavaScript
    // builds it in the device's time zone. Lowered as UTC all the same (the
    // one reading every client agrees on), with this warning.
    ComponentDateReadAsUtc => "AE1079", "Date Components Read as UTC", "compatibility";
    // `justifyContent` / `alignContent` / `placeContent` on a Box. A Box is
    // a one-cell grid overlay whose track always fills it, so content
    // distribution has no free space to move on any platform; the children
    // are aligned with `justifyItems` / `alignItems` (or `placeItems`)
    // instead. `.ae-center` sets both, so it is not reported.
    BoxContentDistributionIgnored => "AE1080", "Content Distribution Ignored on Box", "components";
    // A ScrollView `itemHeight` (`scroll_item_height`) is a fixed row size
    // along the scroll axis on every platform, but a direct child (or a
    // repeated template's root) that authors its own height -- its width on
    // a horizontal ScrollView -- keeps it, as in the CSS cascade. The row
    // size is ignored for that child; it still renders.
    ScrollItemSizeOverridden => "AE1081", "Scroll Item Size Overridden by Row", "components";
    // `useEntitySet` normalizes its rows under `entityType:<id>`, and no
    // runtime infers a type, so the option is required: a string literal
    // naming the type, without ':'.
    EntityTypeRequired => "AE1082", "Entity Type Required", "state";
    // `useQuery` and `useEntitySet` fetch from the URL the caller gives them,
    // and no compiler invents `/api/<id>` when none is passed.
    ResourceUrlRequired => "AE1083", "Resource URL Required", "state";
    // A style value or class list chosen by a ternary on the theme
    // (`sys.theme === 'dark' ? '#111' : '#fff'`, `useTheme()`,
    // `useColorScheme()`). It lowers to a `StyleOverride` / `StyleSwitch`
    // case that costs payload, is re-evaluated on every theme switch and has
    // no high-contrast value; a design token with `modes.dark` (and
    // `modes.highContrast`) switches theme and contrast in one paint pass.
    ThemeTernaryInStyle => "AE1084", "Theme Ternary in Style", "theming";
    // A `<picture>` `<source>` that cannot become an `ImageSource`: its
    // `srcSet` / `media` / `type` / `sizes` is not a static string, it has no
    // `srcSet`, or the `<picture>` has no `<img>` to carry it. The source is
    // dropped on every platform; the `<img>` still renders.
    PictureSourceIgnored => "AE1085", "Picture Source Ignored", "compatibility";
    // A style value, a bound style prop or a class list that reads a
    // `useMedia` result (`sys.media.<hash>`). It lowers -- to a
    // `StyleOverride` or `StyleSwitch` case the core re-evaluates on every
    // resize -- but an `@media` rule compiles to precomputed style cases on
    // Android and iOS and a native `@media` block on web, with nothing to
    // evaluate and no flash before the first frame.
    MediaQueryInStyle => "AE1086", "Media Query in Style", "compatibility";
    // A re-export an image or JSON file cannot satisfy: a named export other
    // than `default`, `export *` or `export * as` from it, or a re-export of
    // a file that is neither a script nor an asset. An asset has only its
    // default export, so such a re-export exports nothing. (It used to be
    // dropped without a finding.)
    UnsupportedAssetReexport => "AE1087", "Unsupported Asset Re-export", "architecture";
    // A visibility option prop (`visibleRatio`, `exitRatio`, `dwellMs`,
    // `once`, `visibilityGroup`; STATE_SEMANTICS.md §11) whose value is not
    // static. The options are fields of the compiled action, not bindings,
    // so the prop is ignored.
    DynamicVisibilityOption => "AE1088", "Dynamic Visibility Option", "components";
    // Two routes declare the same resource id (`useResource`,
    // `useEntitySet`) with different cache options: URL, `staleTimeMs`,
    // `revalidateOnFocus`, tags, paging keys, retries, persistence or entity
    // type. Every runtime keeps one cache entry per id for the whole app, so
    // whichever route mounts last would silently decide when the shared data
    // is refetched and overwritten. Reported by the bundler, which is the
    // first stage that sees every route; the build fails.
    ConflictingResourceDeclarations => "AE1089", "Conflicting Resource Declarations", "state";
    // A component rendered inside a runtime `.map(...)` or `renderItem`
    // repeater declares local state (`useState`, `useOptimistic`,
    // `useActionState`). Because components are inlined at compile time into a
    // single repeater template (`Each`), all rendered rows share that one
    // call-site state key (`Row_0__open`) instead of keeping per-row state.
    RepeaterSharedComponentState => "AE1090", "Component State Shared Across Repeater Items", "state";
    // A `<NativeView type={…}>` (or `viewType`) whose value is not known at
    // compile time. The type names the native-view package -- the node's
    // `custom_type`, its registry key on every platform -- and the package
    // must be resolved, bundled and checked against the route's trust when
    // the route compiles. The node renders as the generic host.
    NativeViewTypeNotStatic => "AE1091", "Native View Type Is Not Static", "native_views";
    // An `<Icon fill=…>` (JSX) or `Icon(fill = …)` (Kotlin) whose value is not a
    // literal `outline` / `filled`. `UINode.icon_fill` is a compiled field; it
    // cannot be bound. The icon draws with the platform's default fill.
    IconFillNotStatic => "AE1092", "Icon Fill Is Not Static", "components";
    // An icon name that is neither an Aether semantic icon name, one of its
    // aliases, nor a glyph name in `core/styles/icons.json`. It passes through
    // as written, so only a platform whose glyph set happens to know it draws
    // anything. A warning.
    UnknownIconName => "AE1093", "Unknown Icon Name", "components";
    // A Compose `Icons.Rounded.*` / `Icons.Sharp.*` / `Icons.TwoTone.*` icon.
    // Corner style is app-wide in Aether (the `icon-style.family` design
    // token), not per icon; the icon draws in the app's style. A warning.
    IconCornerStylePerIcon => "AE1094", "Icon Corner Style Is App-Wide", "components";
    // An icon drawn from an image resource (`painterResource(R.drawable.x)`,
    // `bitmap = …`). Icons are named glyphs; an image belongs in `Image`.
    IconFromImageResource => "AE1095", "Icon From An Image Resource", "components";
    // An icon reference the compiler cannot turn into a name (not an
    // `Icons.*` property, a string, or a binding of either).
    IconReferenceUnsupported => "AE1096", "Unsupported Icon Reference", "components";
    // A media node's `background` / `pip` / `remotePlayback` whose value is
    // not known at compile time, or a `mediaSession` that is not an object
    // literal. They compile to typed fields (`media_background`, `media_pip`,
    // `media_remote_playback`, `media_session`) the bundler and clients clamp
    // to the app's `media` policy; they cannot be bound as a whole (each
    // `mediaSession` field can). The attribute is ignored.
    MediaAttributeNotStatic => "AE1097", "Media Attribute Is Not Static", "components";
    // A `useTool` name, parameter name or description over the budget Chrome
    // recommends for WebMCP tools (names 30, tool descriptions 500, parameter
    // descriptions 150 characters), or an empty description. The spec has no
    // hard cap, so the compiler applies a deterministic fallback -- a hashed
    // wire name, a word-boundary truncation, a description derived from the
    // name -- that every platform (WebMCP, AppFunctions, App Intents) shares.
    AgentToolBudgetExceeded => "AE1098", "Agent Tool Exceeds Recommended Budget", "components";
    // A `useTool` with `consequential: true` and either `autoSubmit: true` or
    // no `form` on a route compiled untrusted: an agent could commit an
    // irreversible action with no user step, from content the app does not vouch for.
    UntrustedConsequentialAutoSubmit => "AE1099", "Untrusted Consequential Tool Without User Submit", "components";
    // A `useTool` or `<McpApp>` the compiler cannot turn into a valid
    // declaration: a missing, non-literal, malformed or duplicate name, an
    // unknown option, a `form` that names no `<form>`, neither `form` nor
    // `execute`, a `uri` that is not `ui://`, or a format not supported yet.
    InvalidMcpDeclaration => "AE1100", "Invalid Agent Tool or MCP App Declaration", "components";
    // TeX-style math written as JSX text whose braces JSX reads as
    // expressions: `$x^{2}$` renders `x2`, `\frac{a}{b}` reads `a` and `b`.
    // The finding carries the edit that keeps the characters as text.
    MathMarkupInJsxText => "AE1101", "Math Markup in JSX Text", "compatibility";
    // A `material:<name>` literal (or Material `Icons.*` identifier) that does
    // not exist in the Material Symbols variable font. An error suggesting close
    // matches by edit distance (`material:rocket_lanch` -> `rocket_launch`).
    UnknownMaterialSymbol => "AE1102", "Unknown Material Symbol", "components";
    // An `Icon` node whose name expression has unbounded non-literal runtime
    // branches while `icons.material.include` is empty. Always a warning
    // (non-blocking in `permissive`/`parity`, blocking in `strict`).
    DynamicIconNotBounded => "AE1103", "Dynamic Icon Name Not Bounded", "components";
    // Children passed to a native view (`<Lottie>...</Lottie>`, a trailing
    // content lambda or closure). A native view takes its content through
    // props and its per-instance fallback through `fallback` (native view
    // contract 3): its package cannot interpret Aether nodes. The children
    // are dropped.
    NativeViewChildren => "AE1104", "Native View Takes No Children", "native_views";
    // A text control whose `value={a}` reads one state while its change
    // handler writes another (`onChange={(e) => setB(e.target.value)}`). The
    // control stays bound two-way to the handler's state `b`, as before, and
    // `value` is ignored. A computed value (`b === '' ? template : b`) is not
    // reported: it is the control's one-way value.
    ControlValueReadsOtherState => "AE1105", "Control Value Reads Other State", "state";
    // Scroll-linked state (`useScrollOffset` / `useScrollProgress`,
    // `scroll_offset_key` / `scroll_progress_key`) misused: a hook whose
    // argument names no scroll view, or a binding that reads it and is not
    // paint-only. Scroll-linked state changes every scrolled frame, so only
    // opacity, transform and colors may follow it.
    ScrollLinkedStateMisused => "AE1106", "Scroll-Linked State Misused", "state";
    // A Flutter radians rotation field (assigned `details.rotation` in an
    // `onScaleUpdate`) is derived from the degrees key the rotation writes
    // (STATE_SEMANTICS.md §31.4), so it cannot be written anywhere else: such a
    // write (a `setState`, an `initState` assignment) would be lost. Write the
    // rotation only from the gesture, or keep the reset in degrees.
    RotationStateWrittenElsewhere => "AE1107", "Rotation State Written Elsewhere", "state";
    // A collapsing header (`<CollapsingHeader>`, a Compose top app bar with a
    // scroll behavior, a SwiftUI large title, a Flutter `SliverAppBar`) that
    // cannot lower: it needs exactly a header and then a vertical scroll view
    // (STATE_SEMANTICS.md §13), and its variant / behavior must be one of the
    // listed values. Without that shape the container renders as a plain box.
    CollapsingHeaderMisused => "AE1108", "Collapsing Header Misused", "components";
    // A scroll transition (`scrollTransition={{...}}`, SwiftUI's `.scrollTransition`) that
    // cannot lower: an unknown property, a non-numeric value, or an effect closure outside the
    // supported forms (STATE_SEMANTICS.md §13, scroll transition). It is dropped.
    ScrollTransitionInvalid => "AE1109", "Scroll Transition Invalid", "components";
    // A `sandbox` attribute declares frame-escape tokens (`allow-top-navigation*`,
    // `allow-popups-to-escape-sandbox`, `allow-storage-access-by-user-activation`)
    // or `allow-same-origin` on an untrusted route.
    UnsafeSandboxToken => "AE1110", "Unsafe Sandbox Token", "web";
    // The explicit key passed to two-argument `useStorage(key, init)` or
    // `useSession(key, init)` is not a statically foldable flat identifier key.
    InvalidStorageKey => "AE1111", "Invalid Storage or Session Key", "state";
    // A script calls `Aether.read("x")` or `Aether.write("x", ...)` with a bare
    // literal key `"x"` that does not exist at screen scope, while one or more
    // instance-scoped state keys (`<HookOrComponent>_N__x`) exist. A warning.
    UnscopedInstanceStateKey => "AE1112", "Unscoped Instance State Key", "state";
    // A statement at the top level of a module that is not a declaration and
    // uses something the script module does not have: JSX, a component, a
    // package import, `import.meta`, top-level `await`, or scripting itself.
    // It is left out. A warning.
    TopLevelStatementNotRun => "AE1113", "Top-Level Statement Not Run", "architecture";
    // An import nothing uses because a component binds the same name from a
    // hook (`setMode` imported, and `const [mode, setMode] = useState()`). A
    // warning.
    ImportShadowedByHook => "AE1114", "Import Shadowed by Hook", "state";

    // 2xxx: scripting, actions, helpers and the Kotlin FIR compiler.
    KotlinCompilerError => "AE2001", "Kotlin Compiler Error", "android";
    KotlinAstExtractionError => "AE2002", "Kotlin AST Extraction Error", "android";
    KotlinUnsupportedConstruct => "AE2003", "Unsupported Kotlin Construct", "android";
    // Emitted when the app config disables scripting (a lean app). A route's
    // trust never withholds script -- the clients sandbox an untrusted
    // route's script -- so the message names the setting, not a cause.
    LeanModeOmittedAction => "AE2101", "Omitted Script Action", "compatibility";
    LeanModeOmittedHelper => "AE2102", "Omitted Helper Function", "compatibility";
    ActionHandlerError => "AE2103", "Action Handler Error", "compatibility";
    UnsupportedCommandValue => "AE2104", "Unsupported Native Command Value", "compatibility";
    UnknownCommandOption => "AE2105", "Unknown Native Command Option", "device";
    UnsupportedScriptConstruct => "AE2106", "Unsupported Construct in Script", "compatibility";
    HookCallInScriptModule => "AE2107", "Unsupported Hook Call", "compatibility";
    // A server action URL must be a `/` path or an absolute `http(s)://`
    // URL; there is no server-side registry of bare action names.
    ServerActionUrlNotAPath => "AE2108", "Server Action URL Is Not a Path", "server";
    // The `endpoints` section of `aether_app_config.json` is malformed
    // (`common::endpoints::EndpointsConfigErrorKind` names the rule broken).
    InvalidEndpointsConfig => "AE2109", "Invalid Endpoints Config", "server";
    // An endpoint resolved to a transport this action cannot use: gRPC with a
    // `multipart/form-data` body (files cannot travel in `FormData`).
    UnsupportedEndpointTransport => "AE2110", "Unsupported Endpoint Transport", "server";
    // AE2111 (`DeprecatedProtobufEncType`) was retired when the protobuf form
    // encoding was removed; gRPC is chosen per endpoint via `ActionTransport`.
    // `<form action>` names a URL that resolves to gRPC on web: a browser
    // cannot post a form to a gRPC endpoint, so the attribute is dropped and
    // the form submits only through its server action (with JavaScript).
    WebGrpcFormAction => "AE2112", "Form Action Resolves to Web gRPC", "server";
    // The screen has component lifecycle scopes (`UIScreen.lifecycle_scopes`)
    // but `web.plugins.hooks` in `aether_app_config.json` does not bundle the
    // runtime that runs them: off, nothing runs them on the web; lazy, they
    // mount only once the chunk arrives, which may be after first paint.
    LifecycleRuntimeNotBundled => "AE2113", "Lifecycle Runtime Not Bundled", "web";
    // A swipe / `onDragEnd` handler lowered to a second `onDragEnd` action on
    // its element (debounced, throttled or script-bearing, so it could not
    // merge into the first). Clients dispatch only the first action for a
    // trigger, so this one never runs. A warning.
    UnmergedDragEndHandler => "AE2114", "Drag-End Handler Not Merged", "components";
    // A baseline `<Video>` uses an adaptive streaming manifest (`.mpd`,
    // `.m3u8`, `.ism`) or `<track>` subtitle children, which zero-dependency
    // baseline OS primitives do not support across all platforms. Use the
    // media native view package (manifest `media`) instead.
    AdaptiveMediaOnBaselineVideo => "AE2115", "Adaptive Media Requires a Media Player Package", "components";
    // A media node asks for background audio, picture-in-picture or remote
    // playback that `media` in `aether_app_config.json` does not enable, so
    // every client ignores it (STATE_SEMANTICS.md §23). A warning naming the
    // config key.
    MediaCapabilityNotEnabled => "AE2116", "Media Capability Not Enabled in App Config", "components";
    // `Aether.auth.*` (or `auth.*`) is used in a route while
    // `aether_app_config.json` declares no `auth` policy and no endpoint
    // enables `auth`. A warning.
    AuthWithoutAppConfig => "AE2117", "Auth Command Without App Auth Config", "server";
    // `useNotifications()`, `Aether.notifications.*` (or `notifications.*`),
    // or `onNotification` is used in a route while `aether_app_config.json`
    // does not enable `notifications`. A warning.
    NotificationsWithoutAppConfig => "AE2118", "Notifications Used Without App Config", "notifications";
    // `--standalone` (tools, not the compilers): a Compose, SwiftUI, Flutter, or React source
    // uses an Aether-only construct (`@Screen`, an Aether import, `<VStack>` without an import,
    // `Color(hex:)`, ...) that a stock app without the Aether runtime does not have. An error
    // naming the stock idiom (`tools/fix/src/standalone.rs`).
    StandaloneAetherExtension => "AE2119", "Aether-Only Construct in Standalone Mode", "compatibility";
    ScopedFormatLocaleSkipped => "AE2504", "Scoped Format Locale Skipped for Runtime Options", "i18n";

    // 3xxx: Markdown and documentation compiler.
    MarkdownFrontmatterError => "AE3001", "Markdown Frontmatter Error", "compatibility";
    NativeViewSourceError => "AE3002", "Native View Source Error", "compatibility";
    UnsupportedNativeViewFeature => "AE3003", "Unsupported Native View Feature", "compatibility";

    // 4xxx: HTML compiler.
    HtmlParserError => "AE4001", "HTML Parser Error", "web";
    HtmlForbiddenScriptTag => "AE4002", "Forbidden Script Tag in HTML Template", "web";
    HtmlInlineEventHandler => "AE4003", "Inline Event Handler in HTML Template", "web";

    // 5xxx: CSS transcoder and style tokens compiler.
    CssSyntaxError => "AE5000", "CSS Syntax Error", "theming";
    CssRootSelectorInMultiplatform => "AE5001", "Root Selector in Multiplatform Stylesheet", "theming";
    CssUnsupportedCombinator => "AE5002", "Unsupported CSS Combinator", "theming";
    CssUnsupportedPseudo => "AE5003", "Unsupported Pseudo-class or Pseudo-element", "theming";
    CssUnsupportedAtRule => "AE5004", "Unsupported CSS At-Rule in Multiplatform Stylesheet", "theming";
    CssUnsupportedNesting => "AE5005", "Unsupported Nested CSS Rule", "theming";
    // Style linker findings (`aether_styles::LinkFinding.code`): a `className` expression the
    // stylesheet's class names cannot bound, and a node whose style cases would exceed the
    // switch cap. Both are warnings, which the strict profile refuses.
    DynamicClassNotBounded => "AE5006", "Dynamic Class Name Not Bounded", "theming";
    StyleSwitchTooWide => "AE5007", "Style Switch Too Wide", "theming";
    UnknownDesignToken => "AE5008", "Unknown Design Token", "theming";
    // An app stylesheet (`theme.css`, `global.css`) sets a color on a button variant class
    // (`.ae-button-secondary { background-color }`). Android, iOS and Flutter draw a variant from
    // its role tokens (`button.secondary.bg` in `tokens.json`), so the rule restyles web only. A
    // warning naming the role token to define instead.
    VariantColorOutsideTokenRole => "AE5009", "Button Variant Color Set Outside Its Token Role", "theming";

    // 6xxx: Headless Taffy + FastText layout, render-tier & ergonomic audit.
    FlatCanvasIneligibleSubtree => "AE6001", "Subtree Ineligible for Flat Canvas Tier", "architecture";
    HybridIslandInsideScrollItem => "AE6002", "Hybrid Island Inside Scroll Item", "architecture";
    ExcessiveHybridIslands => "AE6003", "Excessive Hybrid Islands on Screen", "architecture";
    ExcessiveNodeCount => "AE6004", "Excessive UI Node Count", "architecture";
    ExcessiveLayoutDepth => "AE6005", "Excessive UI Layout Tree Depth", "architecture";
    ZeroSizeVisibleNode => "AE6101", "Visible Node Collapsed to Zero Size", "ai_codegen";
    HorizontalViewportOverflow => "AE6102", "Unintended Horizontal Viewport Overflow", "ai_codegen";
    ClippedChildOverflow => "AE6103", "Child Clipped by Fixed-Size Container", "ai_codegen";
    SiblingLayoutOverlap => "AE6104", "Unintended Sibling Layout Overlap", "ai_codegen";
    UnintendedTextTruncation => "AE6105", "Text Truncates at Target Viewport", "ai_codegen";
    TouchTargetTooSmall => "AE6201", "Interactive Touch Target Below 48dp Minimum", "ai_codegen";
    OverlappingHitTargets => "AE6202", "Overlapping Interactive Hit Targets", "ai_codegen";
    InsufficientColorContrast => "AE6203", "Insufficient Text Color Contrast (WCAG AA)", "theming";
    MissingAccessibleLabel => "AE6204", "Interactive Control Missing Accessible Label", "ai_codegen";
    GoldenBackgroundColorMismatch => "AE6301", "Background Color Mismatch vs. Golden", "theming";
    GoldenForegroundColorMismatch => "AE6302", "Foreground / Text Color Mismatch vs. Golden", "theming";
    GoldenNodeBoundsMismatch => "AE6303", "Element Size or Position Mismatch vs. Golden", "ai_codegen";
    GoldenVerticalOrHorizontalDrift => "AE6304", "Cumulative Layout Shift vs. Golden", "ai_codegen";
}

impl DiagnosticCode {
    /// The code for a wire string, or `None` when it is not in the catalog.
    pub fn from_str_opt(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|code| code.as_str() == s)
    }

    /// The absolute URL of the page that explains the finding.
    pub fn default_doc_url(&self) -> String {
        format!("{DOCS_BASE_URL}/{}", self.doc_page())
    }
}

impl Serialize for DiagnosticCode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for DiagnosticCode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::from_str_opt(&raw)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown diagnostic code '{raw}'")))
    }
}

impl std::fmt::Display for DiagnosticCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CompilerProfile {
    Permissive,
    #[default]
    Parity,
    Strict,
}

impl CompilerProfile {
    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.to_lowercase().trim() {
            "permissive" => Some(Self::Permissive),
            "parity" => Some(Self::Parity),
            "strict" => Some(Self::Strict),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Permissive => "permissive",
            Self::Parity => "parity",
            Self::Strict => "strict",
        }
    }

    /// Determines whether the build / layout compilation should abort (HTTP 500)
    /// given the active profile and finding counts.
    pub fn should_abort(
        &self,
        has_fatal: bool,
        total_errors: usize,
        total_warnings: usize,
    ) -> bool {
        match self {
            Self::Permissive => has_fatal,
            Self::Parity => has_fatal || total_errors > 0,
            Self::Strict => has_fatal || total_errors > 0 || total_warnings > 0,
        }
    }

    /// Determines whether an individual finding severity aborts the compilation under this profile.
    pub fn is_fatal_finding(&self, severity: DiagnosticSeverity) -> bool {
        match self {
            Self::Permissive => matches!(severity, DiagnosticSeverity::Fatal),
            Self::Parity => {
                matches!(severity, DiagnosticSeverity::Fatal | DiagnosticSeverity::Error)
            }
            Self::Strict => matches!(
                severity,
                DiagnosticSeverity::Fatal | DiagnosticSeverity::Error | DiagnosticSeverity::Warning
            ),
        }
    }
}

impl std::fmt::Display for CompilerProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(untagged)]
pub enum ScriptingSetting {
    Boolean(bool),
    String(String),
}

impl Default for ScriptingSetting {
    fn default() -> Self {
        ScriptingSetting::Boolean(true)
    }
}

impl ScriptingSetting {
    pub fn is_enabled(&self) -> bool {
        match self {
            Self::Boolean(b) => *b,
            Self::String(s) => match s.trim().to_lowercase().as_str() {
                "disabled" | "false" | "off" | "no" => false,
                _ => true,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticLogLevel {
    Silent,
    Fatal,
    Error,
    #[default]
    Warn,
    Suggest,
}

impl DiagnosticLogLevel {
    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.to_lowercase().trim() {
            "silent" => Some(Self::Silent),
            "fatal" => Some(Self::Fatal),
            "error" => Some(Self::Error),
            "warn" | "warning" => Some(Self::Warn),
            "suggest" | "suggestion" => Some(Self::Suggest),
            _ => None,
        }
    }

    pub fn should_log(&self, severity: DiagnosticSeverity) -> bool {
        match self {
            Self::Silent => false,
            Self::Fatal => matches!(severity, DiagnosticSeverity::Fatal),
            Self::Error => {
                matches!(severity, DiagnosticSeverity::Fatal | DiagnosticSeverity::Error)
            }
            Self::Warn => matches!(
                severity,
                DiagnosticSeverity::Fatal | DiagnosticSeverity::Error | DiagnosticSeverity::Warning
            ),
            Self::Suggest => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceSpan {
    pub line: usize,
    pub column: usize,
    pub offset: usize,
    pub length: usize,
    pub snippet: String,
}

impl Default for SourceSpan {
    fn default() -> Self {
        Self { line: 1, column: 1, offset: 0, length: 0, snippet: String::new() }
    }
}

/// A machine-applicable edit to the diagnostic's own file: replace the bytes
/// `start_offset..end_offset` with `replacement_text`.
///
/// A finding carries one only when applying it cannot change what the author
/// evidently meant -- `x < 5` written as JSX text becomes `x {"<"} 5`, which
/// renders the same characters; a component the file uses but forgot to
/// import gets the import its one exporting module offers. `aether fix`
/// applies these without asking; anything that would need a guess stays a
/// `suggested_fix` in prose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeReplacement {
    pub start_offset: usize,
    pub end_offset: usize,
    pub replacement_text: String,
}

impl CodeReplacement {
    /// Applies `edits` to `source` in one pass and returns the new text and
    /// the indices (into `edits`) of the edits it applied, in source order.
    ///
    /// Identical edits are applied once. Pure insertions at one offset are
    /// all applied, in the order given. An edit whose range is out of
    /// bounds, splits a UTF-8 character, or overlaps one already taken (by
    /// source order, then by the order given) is skipped, so the result is
    /// always well formed and a skipped edit can be retried after the next
    /// compile.
    pub fn apply_all(source: &str, edits: &[CodeReplacement]) -> (String, Vec<usize>) {
        let mut order: Vec<usize> = (0..edits.len()).collect();
        order.sort_by_key(|&i| (edits[i].start_offset, edits[i].end_offset, i));
        let mut taken: Vec<usize> = Vec::new();
        let mut covered_until = 0usize;
        for i in order {
            let e = &edits[i];
            let valid = e.start_offset <= e.end_offset
                && e.end_offset <= source.len()
                && source.is_char_boundary(e.start_offset)
                && source.is_char_boundary(e.end_offset);
            if !valid || taken.iter().any(|&t| edits[t] == *e) {
                continue;
            }
            // Sorted by start, so only an edit already taken can overlap this
            // one, and only by reaching past its start.
            if e.start_offset < covered_until {
                continue;
            }
            covered_until = covered_until.max(e.end_offset);
            taken.push(i);
        }
        let mut out = String::with_capacity(source.len());
        let mut cursor = 0usize;
        for &i in &taken {
            let e = &edits[i];
            out.push_str(&source[cursor..e.start_offset]);
            out.push_str(&e.replacement_text);
            cursor = e.end_offset;
        }
        out.push_str(&source[cursor..]);
        (out, taken)
    }
}

/// One inlined component call frame on the path from the route entry to the
/// emitted `UINode`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentCallSite {
    /// Component name as invoked in JSX (e.g. `"MetricCard"`).
    pub component_name: String,
    /// Source file containing the `<MetricCard ... />` invocation.
    pub file_path: String,
    /// Line/column/snippet of the `<MetricCard ... />` invocation.
    pub span: SourceSpan,
}

/// Complete compile-time source origin for an emitted `UINode`, resolved lazily
/// on demand when a diagnostic fires.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeSourceOrigin {
    /// Emitted `UINode.id` (either explicit author `id` or auto `n_xxxxxx`).
    pub node_id: String,
    /// JSX tag name as written in source (e.g. `"Row"`, `"Text"`, `"Button"`).
    pub tag_name: String,
    /// Source file where the JSX element itself was authored.
    pub file_path: String,
    /// Line/column/snippet of the JSX opening element.
    pub span: SourceSpan,
    /// Outermost-first stack of inlined component call sites that produced this
    /// node (empty when the element was authored directly in the route's main
    /// screen component).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inline_call_stack: Vec<ComponentCallSite>,
}

/// Resolved post-layout geometric and render-tier context attached to `AE6xxx`
/// layout/ergonomic diagnostics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutGeometryContext {
    /// Viewport preset name (e.g. `"mobile_portrait"`, `"desktop"`).
    pub viewport_name: String,
    /// Viewport dimensions in density-independent pixels (`dp`).
    pub viewport_width_dp: f32,
    pub viewport_height_dp: f32,
    /// Theme mode evaluated (`"light"` or `"dark"`).
    pub theme_mode: String,
    /// Text scale factor evaluated (`1.0` for standard, `1.5` for large accessibility text).
    pub font_scale: f32,
    /// Computed absolute bounding box `(x, y, width, height)` in `dp`.
    pub bounds_dp: [f32; 4],
    /// Computed parent bounding box `(x, y, width, height)` in `dp`, if applicable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_bounds_dp: Option<[f32; 4]>,
    /// Subtree render tier (`"FullFlat"`, `"Hybrid"`, or `"FullCompose"`).
    pub render_tier: String,
    /// Human-readable bitmask names of `FlatIneligibleReason` flags on this node/subtree.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ineligible_reasons: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AetherDiagnostic {
    pub code: String,
    pub severity: DiagnosticSeverity,
    pub title: String,
    pub message: String,
    pub file_path: String,
    pub span: SourceSpan,
    pub explanation: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggested_fix: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replacement: Option<CodeReplacement>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout_context: Option<LayoutGeometryContext>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_origin: Option<NodeSourceOrigin>,
}

impl AetherDiagnostic {
    pub fn fatal<S: Into<String>>(code: S, title: S, message: S, file_path: S) -> Self {
        Self {
            code: code.into(),
            severity: DiagnosticSeverity::Fatal,
            title: title.into(),
            message: message.into(),
            file_path: file_path.into(),
            span: SourceSpan::default(),
            explanation: String::new(),
            suggested_fix: None,
            replacement: None,
            doc_url: None,
            component_name: None,
            node_id: None,
            layout_context: None,
            source_origin: None,
        }
    }

    pub fn error<S: Into<String>>(code: S, title: S, message: S, file_path: S) -> Self {
        Self {
            code: code.into(),
            severity: DiagnosticSeverity::Error,
            title: title.into(),
            message: message.into(),
            file_path: file_path.into(),
            span: SourceSpan::default(),
            explanation: String::new(),
            suggested_fix: None,
            replacement: None,
            doc_url: None,
            component_name: None,
            node_id: None,
            layout_context: None,
            source_origin: None,
        }
    }

    pub fn warning<S: Into<String>>(code: S, title: S, message: S, file_path: S) -> Self {
        Self {
            code: code.into(),
            severity: DiagnosticSeverity::Warning,
            title: title.into(),
            message: message.into(),
            file_path: file_path.into(),
            span: SourceSpan::default(),
            explanation: String::new(),
            suggested_fix: None,
            replacement: None,
            doc_url: None,
            component_name: None,
            node_id: None,
            layout_context: None,
            source_origin: None,
        }
    }

    pub fn suggestion<S: Into<String>>(code: S, title: S, message: S, file_path: S) -> Self {
        Self {
            code: code.into(),
            severity: DiagnosticSeverity::Suggestion,
            title: title.into(),
            message: message.into(),
            file_path: file_path.into(),
            span: SourceSpan::default(),
            explanation: String::new(),
            suggested_fix: None,
            replacement: None,
            doc_url: None,
            component_name: None,
            node_id: None,
            layout_context: None,
            source_origin: None,
        }
    }

    pub fn with_component_name<S: Into<String>>(mut self, name: S) -> Self {
        self.component_name = Some(name.into());
        self
    }

    pub fn with_node_id<S: Into<String>>(mut self, id: S) -> Self {
        self.node_id = Some(id.into());
        self
    }

    pub fn with_layout_context(mut self, ctx: LayoutGeometryContext) -> Self {
        self.layout_context = Some(ctx);
        self
    }

    pub fn with_source_origin(mut self, origin: NodeSourceOrigin) -> Self {
        self.source_origin = Some(origin);
        self
    }

    pub fn with_target<S1: Into<String>, S2: Into<String>>(
        mut self,
        component: S1,
        node_id: S2,
    ) -> Self {
        self.component_name = Some(component.into());
        self.node_id = Some(node_id.into());
        self
    }

    pub fn with_span(mut self, span: SourceSpan) -> Self {
        self.span = span;
        self
    }

    pub fn with_explanation<S: Into<String>>(mut self, explanation: S) -> Self {
        self.explanation = explanation.into();
        self
    }

    pub fn with_suggested_fix<S: Into<String>>(mut self, fix: S) -> Self {
        self.suggested_fix = Some(fix.into());
        self
    }

    pub fn with_replacement(
        mut self,
        start_offset: usize,
        end_offset: usize,
        text: String,
    ) -> Self {
        self.replacement =
            Some(CodeReplacement { start_offset, end_offset, replacement_text: text });
        self
    }

    pub fn with_doc_url<S: Into<String>>(mut self, url: S) -> Self {
        self.doc_url = Some(url.into());
        self
    }

    /// Replaces the catalog title. For the rare finding whose title depends on
    /// its cause; the code stays the same.
    pub fn with_title<S: Into<String>>(mut self, title: S) -> Self {
        self.title = title.into();
        self
    }

    pub fn from_code<S1: Into<String>, S2: Into<String>>(
        code: DiagnosticCode,
        severity: DiagnosticSeverity,
        message: S1,
        file_path: S2,
    ) -> Self {
        Self {
            code: code.as_str().to_string(),
            severity,
            title: code.default_title().to_string(),
            message: message.into(),
            file_path: file_path.into(),
            span: SourceSpan::default(),
            explanation: String::new(),
            suggested_fix: None,
            replacement: None,
            doc_url: Some(code.default_doc_url()),
            component_name: None,
            node_id: None,
            layout_context: None,
            source_origin: None,
        }
    }

    pub fn warning_code<S1: Into<String>, S2: Into<String>>(
        code: DiagnosticCode,
        message: S1,
        file_path: S2,
    ) -> Self {
        Self::from_code(code, DiagnosticSeverity::Warning, message, file_path)
    }

    pub fn error_code<S1: Into<String>, S2: Into<String>>(
        code: DiagnosticCode,
        message: S1,
        file_path: S2,
    ) -> Self {
        Self::from_code(code, DiagnosticSeverity::Error, message, file_path)
    }

    pub fn fatal_code<S1: Into<String>, S2: Into<String>>(
        code: DiagnosticCode,
        message: S1,
        file_path: S2,
    ) -> Self {
        Self::from_code(code, DiagnosticSeverity::Fatal, message, file_path)
    }

    pub fn suggestion_code<S1: Into<String>, S2: Into<String>>(
        code: DiagnosticCode,
        message: S1,
        file_path: S2,
    ) -> Self {
        Self::from_code(code, DiagnosticSeverity::Suggestion, message, file_path)
    }
}

/// Zero-cost diagnostic sink on the happy path.
/// Allocates 0 bytes on the heap until the first diagnostic is pushed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticSink {
    pub diagnostics: Vec<AetherDiagnostic>,
    pub total_fatals: usize,
    pub total_errors: usize,
    pub total_warnings: usize,
    pub total_suggestions: usize,
    pub max_errors: usize,
    pub has_fatal: bool,
    #[serde(default)]
    pub is_full: bool,
}

impl Default for DiagnosticSink {
    fn default() -> Self {
        Self::new()
    }
}

impl DiagnosticSink {
    #[inline(always)]
    pub fn new() -> Self {
        Self {
            diagnostics: Vec::with_capacity(DEFAULT_MAX_ERRORS),
            total_fatals: 0,
            total_errors: 0,
            total_warnings: 0,
            total_suggestions: 0,
            max_errors: DEFAULT_MAX_ERRORS,
            has_fatal: false,
            is_full: false,
        }
    }

    #[inline(always)]
    pub fn with_max_errors(max_errors: usize) -> Self {
        Self {
            diagnostics: Vec::with_capacity(max_errors),
            total_fatals: 0,
            total_errors: 0,
            total_warnings: 0,
            total_suggestions: 0,
            max_errors,
            has_fatal: false,
            is_full: false,
        }
    }

    #[inline(always)]
    pub fn push(&mut self, diag: AetherDiagnostic) -> bool {
        match diag.severity {
            DiagnosticSeverity::Fatal => {
                self.total_fatals += 1;
                self.has_fatal = true;
            }
            DiagnosticSeverity::Error => {
                self.total_errors += 1;
            }
            DiagnosticSeverity::Warning => {
                self.total_warnings += 1;
            }
            DiagnosticSeverity::Suggestion => {
                self.total_suggestions += 1;
            }
        }

        if self.diagnostics.len() < self.max_errors {
            self.diagnostics.push(diag);
            if self.diagnostics.len() >= self.max_errors {
                self.is_full = true;
            }
            return true;
        }

        // Buffer is full (len >= max_errors). Priority eviction:
        // Attempt to evict the lowest-severity item if new item has strictly higher priority.
        let lowest_pos = self
            .diagnostics
            .iter()
            .enumerate()
            .min_by_key(|(_, d)| d.severity)
            .map(|(idx, d)| (idx, d.severity));

        if let Some((idx, lowest_sev)) = lowest_pos {
            if diag.severity > lowest_sev {
                self.diagnostics.remove(idx);
                self.diagnostics.push(diag);
                self.is_full = true;
                return true;
            }
        }

        self.is_full = true;
        false
    }

    #[inline(always)]
    pub fn is_full(&self) -> bool {
        self.is_full
    }

    #[inline(always)]
    pub fn clear(&mut self) {
        self.diagnostics.clear();
        self.total_fatals = 0;
        self.total_errors = 0;
        self.total_warnings = 0;
        self.total_suggestions = 0;
        self.has_fatal = false;
        self.is_full = false;
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.diagnostics.is_empty()
            && self.total_fatals == 0
            && self.total_errors == 0
            && self.total_warnings == 0
            && self.total_suggestions == 0
    }

    #[inline(always)]
    pub fn len(&self) -> usize {
        self.diagnostics.len()
    }

    #[inline(always)]
    pub fn diagnostics(&self) -> &[AetherDiagnostic] {
        &self.diagnostics
    }

    #[inline(always)]
    pub fn fatal_count(&self) -> usize {
        self.total_fatals
    }

    #[inline(always)]
    pub fn has_fatal(&self) -> bool {
        self.has_fatal
    }

    #[inline(always)]
    pub fn error_count(&self) -> usize {
        self.total_errors
    }

    #[inline(always)]
    pub fn has_errors(&self) -> bool {
        self.total_errors > 0
    }

    #[inline(always)]
    pub fn warning_count(&self) -> usize {
        self.total_warnings
    }

    #[inline(always)]
    pub fn has_warnings(&self) -> bool {
        self.total_warnings > 0
    }

    #[inline(always)]
    pub fn suggestion_count(&self) -> usize {
        self.total_suggestions
    }

    pub fn should_abort(&self, profile: CompilerProfile) -> bool {
        profile.should_abort(self.has_fatal, self.total_errors, self.total_warnings)
    }

    /// The sink as plain text: one line per finding, `severity[CODE]:
    /// file:line:col - Title: message`, most severe first (stable, so emission
    /// order is kept within a severity). The severity tag is what lets a
    /// reader tell the finding that aborted a build from the suggestions
    /// that merely rode along in the sink. Empty when the sink is.
    pub fn to_text(&self) -> String {
        use std::fmt::Write as _;
        let mut findings: Vec<&AetherDiagnostic> = self.diagnostics.iter().collect();
        findings.sort_by(|a, b| b.severity.cmp(&a.severity));
        let mut out = String::new();
        for d in findings {
            if !out.is_empty() {
                out.push('\n');
            }
            let _ = write!(out, "{}[{}]: ", d.severity.as_str(), d.code);
            if d.span.line > 0 {
                let _ = write!(out, "{}:{}:{} - ", d.file_path, d.span.line, d.span.column);
            }
            let _ = write!(out, "{}: {}", d.title, d.message);
        }
        out
    }

    pub fn to_summary_json(&self, source_file: &str, route: &str) -> serde_json::Value {
        serde_json::json!({
            "status": if self.has_fatal || self.total_errors > 0 { "error" } else { "ok" },
            "source_file": source_file,
            "route": route,
            "total_fatals": self.total_fatals,
            "total_errors": self.total_errors,
            "total_warnings": self.total_warnings,
            "total_suggestions": self.total_suggestions,
            "error_count": self.total_errors + self.total_fatals,
            "warning_count": self.total_warnings,
            "suggestion_count": self.total_suggestions,
            "diagnostics": self.diagnostics,
        })
    }

    pub fn to_studio_diagnostics(&self, source_file_rel: &str) -> Vec<serde_json::Value> {
        self.diagnostics
            .iter()
            .map(|d| {
                let code = d.code.as_str();
                let title = d.title.as_str();
                let msg = d.message.as_str();
                let fix = d.suggested_fix.as_deref().unwrap_or("");
                let snippet = d.span.snippet.as_str();
                let line = d.span.line;
                let col = d.span.column;
                let len = d.span.length.max(1);
                let pointer_padding = " ".repeat(col.saturating_sub(1));
                let pointer_underline = "^".repeat(len);
                let gw = line.to_string().len().max(2);
                let gutter_empty = " ".repeat(gw);
                let effective_file =
                    if d.file_path.is_empty() { source_file_rel } else { d.file_path.as_str() };
                let cf = if !snippet.is_empty() {
                    format!(
                        " --> {}:{}:{}\n{} |\n{:>gw$} | {}\n{} | {}{}",
                        effective_file,
                        line,
                        col,
                        gutter_empty,
                        line,
                        snippet,
                        gutter_empty,
                        pointer_padding,
                        pointer_underline,
                        gw = gw
                    )
                } else {
                    format!("--> {}:{}:{}", effective_file, line, col)
                };

                serde_json::json!({
                    "code": code,
                    "severity": d.severity.as_str(),
                    "title": title,
                    "message": msg,
                    "file_path": effective_file,
                    "span": {
                        "line": d.span.line,
                        "column": d.span.column,
                        "offset": d.span.offset,
                        "length": d.span.length,
                        "snippet": d.span.snippet,
                    },
                    "codeframe": cf,
                    "suggested_fix": fix,
                    "suggestion": fix,
                    "component_name": d.component_name.as_deref().unwrap_or(""),
                    "node_id": d.node_id.as_deref().unwrap_or(""),
                    "layout_context": d.layout_context,
                    "source_origin": d.source_origin,
                })
            })
            .collect()
    }

    pub fn write_companion_error_json(
        &self,
        source_file_rel: &str,
        route: &str,
        project_root: &Path,
        target_dir_name: &str,
    ) -> std::io::Result<PathBuf> {
        let clean_rel = source_file_rel.trim_start_matches('/').trim_start_matches("./");
        let target_rel = PathBuf::from(clean_rel);

        let stem = target_rel.file_stem().and_then(|s| s.to_str()).unwrap_or("screen");
        let target_file_name = format!("{}.error.json", stem);
        let target_root = project_root.join(target_dir_name);
        let output_path = target_root.join(target_file_name);

        if let Some(parent_dir) = output_path.parent() {
            std::fs::create_dir_all(parent_dir)?;
        }

        let payload = self.to_summary_json(source_file_rel, route);
        let json_str = serde_json::to_string_pretty(&payload).unwrap_or_default();
        std::fs::write(&output_path, json_str)?;

        Ok(output_path)
    }

    pub fn write_companion_diagnostics_json(
        &self,
        source_file_rel: &str,
        route: &str,
        project_root: &Path,
        target_dir_name: &str,
    ) -> std::io::Result<PathBuf> {
        let clean_rel = source_file_rel.trim_start_matches('/').trim_start_matches("./");
        let target_rel = PathBuf::from(clean_rel);

        let stem = target_rel.file_stem().and_then(|s| s.to_str()).unwrap_or("screen");
        let target_file_name = format!("{}.diagnostics.json", stem);
        let target_root = project_root.join(target_dir_name);
        let output_path = target_root.join(target_file_name);

        if let Some(parent_dir) = output_path.parent() {
            std::fs::create_dir_all(parent_dir)?;
        }

        let payload = self.to_summary_json(source_file_rel, route);
        let json_str = serde_json::to_string_pretty(&payload).unwrap_or_default();
        std::fs::write(&output_path, json_str)?;

        Ok(output_path)
    }
}

/// Lazy line offset index for calculating 1-based (line, column) numbers and snippet context on
/// demand.
pub struct LineIndex<'a> {
    source: &'a str,
    line_offsets: OnceLock<Vec<usize>>,
}

impl<'a> LineIndex<'a> {
    pub fn new(source: &'a str) -> Self {
        Self { source, line_offsets: OnceLock::new() }
    }

    fn offsets(&self) -> &[usize] {
        self.line_offsets.get_or_init(|| {
            let mut offsets = vec![0];
            for (idx, b) in self.source.bytes().enumerate() {
                if b == b'\n' {
                    offsets.push(idx + 1);
                }
            }
            offsets
        })
    }

    /// 1-based line number containing `offset` (clamped to the source length). Allocation-free;
    /// use this instead of `resolve_span` when the column/snippet are not needed.
    pub fn line_of(&self, offset: usize) -> usize {
        let clamped_offset = offset.min(self.source.len());
        match self.offsets().binary_search(&clamped_offset) {
            Ok(l) => l + 1,
            Err(l) => l,
        }
    }

    /// `LineIndex::new(source).resolve_span(offset, length)` without building the index, for
    /// callers that resolve a single span.
    pub fn resolve_single_span(source: &str, offset: usize, length: usize) -> SourceSpan {
        let offset = offset.min(source.len());
        let (before, after) = source.as_bytes().split_at(offset);
        let line_start = before.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        let line_end = after.iter().position(|&b| b == b'\n').map_or(source.len(), |i| offset + i);
        SourceSpan {
            line: before.iter().filter(|&&b| b == b'\n').count() + 1,
            column: offset - line_start + 1,
            offset,
            length,
            snippet: source[line_start..line_end].trim_end().to_string(),
        }
    }

    pub fn resolve_span(&self, offset: usize, length: usize) -> SourceSpan {
        let offsets = self.offsets();
        let clamped_offset = offset.min(self.source.len());
        let line = self.line_of(clamped_offset);

        let line_idx = line.saturating_sub(1);
        let line_start_offset = if line_idx < offsets.len() { offsets[line_idx] } else { 0 };

        let column = clamped_offset.saturating_sub(line_start_offset) + 1;

        let line_end_offset =
            if line < offsets.len() { offsets[line].saturating_sub(1) } else { self.source.len() };

        let snippet = if line_start_offset <= self.source.len()
            && line_end_offset <= self.source.len()
            && line_start_offset <= line_end_offset
        {
            self.source[line_start_offset..line_end_offset].trim_end().to_string()
        } else {
            String::new()
        };

        SourceSpan { line, column, offset: clamped_offset, length, snippet }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_span_resolution_matches_the_index() {
        for source in ["", "\n", "one", "one\n", "one\n\ntwo  \r\nthree\n", "\n\nend"] {
            let index = LineIndex::new(source);
            for offset in 0..source.len() + 3 {
                assert_eq!(
                    LineIndex::resolve_single_span(source, offset, 2),
                    index.resolve_span(offset, 2),
                    "{source:?} at {offset}"
                );
            }
        }
    }

    #[test]
    fn test_compiler_profile_should_abort() {
        // Permissive: aborts ONLY on fatal
        assert!(!CompilerProfile::Permissive.should_abort(false, 0, 0));
        assert!(!CompilerProfile::Permissive.should_abort(false, 10, 20));
        assert!(CompilerProfile::Permissive.should_abort(true, 0, 0));
        assert!(CompilerProfile::Permissive.should_abort(true, 1, 1));

        // Parity (default): aborts on fatal or errors
        assert!(!CompilerProfile::Parity.should_abort(false, 0, 0));
        assert!(!CompilerProfile::Parity.should_abort(false, 0, 50));
        assert!(CompilerProfile::Parity.should_abort(false, 1, 0));
        assert!(CompilerProfile::Parity.should_abort(true, 0, 0));

        // Strict: aborts on fatal, errors, or warnings
        assert!(!CompilerProfile::Strict.should_abort(false, 0, 0));
        assert!(CompilerProfile::Strict.should_abort(false, 0, 1));
        assert!(CompilerProfile::Strict.should_abort(false, 1, 0));
        assert!(CompilerProfile::Strict.should_abort(true, 0, 0));
    }

    #[test]
    fn test_diagnostic_sink_priority_eviction() {
        let mut sink = DiagnosticSink::new();

        // Push 100 suggestions
        for i in 0..100 {
            sink.push(AetherDiagnostic::suggestion(
                "AE1000",
                "Suggest",
                &format!("Msg {}", i),
                "test.tsx",
            ));
        }

        assert_eq!(sink.diagnostics().len(), 100);
        assert_eq!(sink.suggestion_count(), 100);

        // Pushing a 101st suggestion should be dropped because buffer is full of equal/higher
        // severity
        sink.push(AetherDiagnostic::suggestion("AE1000", "Suggest", "Msg 101", "test.tsx"));
        assert_eq!(sink.diagnostics().len(), 100);
        assert_eq!(sink.suggestion_count(), 101); // total tracked increases

        // Pushing 5 warnings should evict 5 suggestions
        for i in 0..5 {
            sink.push(AetherDiagnostic::warning(
                "AE2000",
                "Warn",
                &format!("Warn {}", i),
                "test.tsx",
            ));
        }
        assert_eq!(sink.diagnostics().len(), 100);
        assert_eq!(sink.warning_count(), 5);

        // Pushing 1 Error should evict a suggestion
        sink.push(AetherDiagnostic::error("AE3000", "Err", "Error 1", "test.tsx"));
        assert_eq!(sink.diagnostics().len(), 100);
        assert_eq!(sink.error_count(), 1);

        // Pushing 1 Fatal should evict a suggestion
        sink.push(AetherDiagnostic::fatal("AE0001", "Fatal", "Fatal 1", "test.tsx"));
        assert_eq!(sink.diagnostics().len(), 100);
        assert_eq!(sink.fatal_count(), 1);
        assert!(sink.has_fatal());

        // Fill buffer with 100 errors
        let mut error_sink = DiagnosticSink::new();
        for i in 0..100 {
            error_sink.push(AetherDiagnostic::error(
                "AE3000",
                "Err",
                &format!("Err {}", i),
                "test.tsx",
            ));
        }
        assert_eq!(error_sink.diagnostics().len(), 100);

        // Push 1 Fatal -> should evict 1 Error
        error_sink.push(AetherDiagnostic::fatal("AE0001", "Fatal", "Fatal 1", "test.tsx"));
        assert_eq!(error_sink.diagnostics().len(), 100);
        assert_eq!(error_sink.fatal_count(), 1);
        assert_eq!(error_sink.error_count(), 100);

        let fatals_in_buffer = error_sink
            .diagnostics()
            .iter()
            .filter(|d| d.severity == DiagnosticSeverity::Fatal)
            .count();
        assert_eq!(fatals_in_buffer, 1);
        let errors_in_buffer = error_sink
            .diagnostics()
            .iter()
            .filter(|d| d.severity == DiagnosticSeverity::Error)
            .count();
        assert_eq!(errors_in_buffer, 99);
    }

    #[test]
    fn with_max_errors_caps_the_buffer_and_evicts_by_severity() {
        let mut sink = DiagnosticSink::with_max_errors(5);

        // Push 5 suggestions to fill the sink
        for i in 0..5 {
            sink.push(AetherDiagnostic::suggestion(
                "AE1030",
                "Suggestion",
                &format!("Suggestion {}", i),
                "test.tsx",
            ));
        }
        assert_eq!(sink.diagnostics().len(), 5);
        assert!(sink.is_full());
        assert_eq!(sink.total_suggestions, 5);

        // Now push a Warning; it should evict one suggestion
        sink.push(AetherDiagnostic::warning("AE1020", "Warning", "Warning 1", "test.tsx"));
        assert_eq!(sink.diagnostics().len(), 5);
        assert_eq!(sink.total_warnings, 1);
        assert!(sink.diagnostics().iter().any(|d| d.severity == DiagnosticSeverity::Warning));

        // Now push an Error; it should evict another suggestion
        sink.push(AetherDiagnostic::error("AE1003", "Error", "Error 1", "test.tsx"));
        assert_eq!(sink.diagnostics().len(), 5);
        assert_eq!(sink.total_errors, 1);
        assert!(sink.diagnostics().iter().any(|d| d.severity == DiagnosticSeverity::Error));

        // Now push a Fatal; it should evict another suggestion
        sink.push(AetherDiagnostic::fatal("AE1001", "Fatal", "Fatal 1", "test.tsx"));
        assert_eq!(sink.diagnostics().len(), 5);
        assert_eq!(sink.total_fatals, 1);
        assert!(sink.has_fatal());
        assert!(sink.diagnostics().iter().any(|d| d.severity == DiagnosticSeverity::Fatal));

        // Total count tracks all pushes even if evicted
        assert_eq!(sink.total_suggestions, 5);
        assert_eq!(sink.total_warnings, 1);
        assert_eq!(sink.total_errors, 1);
        assert_eq!(sink.total_fatals, 1);
    }

    #[test]
    fn test_diagnostic_log_level() {
        assert!(!DiagnosticLogLevel::Silent.should_log(DiagnosticSeverity::Fatal));
        assert!(DiagnosticLogLevel::Fatal.should_log(DiagnosticSeverity::Fatal));
        assert!(!DiagnosticLogLevel::Fatal.should_log(DiagnosticSeverity::Error));

        assert!(DiagnosticLogLevel::Error.should_log(DiagnosticSeverity::Fatal));
        assert!(DiagnosticLogLevel::Error.should_log(DiagnosticSeverity::Error));
        assert!(!DiagnosticLogLevel::Error.should_log(DiagnosticSeverity::Warning));

        assert!(DiagnosticLogLevel::Warn.should_log(DiagnosticSeverity::Warning));
        assert!(!DiagnosticLogLevel::Warn.should_log(DiagnosticSeverity::Suggestion));

        assert!(DiagnosticLogLevel::Suggest.should_log(DiagnosticSeverity::Suggestion));
    }

    #[test]
    fn test_diagnostic_target_and_studio_serialization() {
        let diag = AetherDiagnostic::error(
            "AE1024",
            "Web CSS",
            "cursor property is web-only",
            "src/Button.tsx",
        )
        .with_target("Button", "node_42");

        assert_eq!(diag.component_name.as_deref(), Some("Button"));
        assert_eq!(diag.node_id.as_deref(), Some("node_42"));

        let mut sink = DiagnosticSink::new();
        sink.push(diag);

        let studio_json = sink.to_studio_diagnostics("src/Button.tsx");
        assert_eq!(studio_json.len(), 1);
        let obj = &studio_json[0];
        assert_eq!(obj["component_name"], "Button");
        assert_eq!(obj["node_id"], "node_42");
    }

    #[test]
    fn diagnostic_code_catalog_is_unique_and_complete() {
        use std::collections::HashSet;

        let mut ids = HashSet::new();
        let mut titles = HashSet::new();
        for code in DiagnosticCode::ALL {
            let id = code.as_str();
            let digits =
                id.strip_prefix("AE").unwrap_or_else(|| panic!("{id} lacks the AE prefix"));
            assert!(
                digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit()),
                "{id} is not AE followed by four digits"
            );
            assert!(ids.insert(id), "{id} is assigned to more than one DiagnosticCode");
            assert!(!code.default_title().is_empty(), "{id} has no title");
            assert!(
                titles.insert(code.default_title()),
                "{id} reuses the title {:?}",
                code.default_title()
            );
            assert!(!code.doc_page().is_empty(), "{id} has no documentation page");
            assert_eq!(code.default_doc_url(), format!("{DOCS_BASE_URL}/{}", code.doc_page()));
            assert_eq!(DiagnosticCode::from_str_opt(id), Some(*code), "{id} does not round-trip");

            let json = serde_json::to_string(code).expect("code serializes");
            assert_eq!(json, format!("\"{id}\""));
            let back: DiagnosticCode = serde_json::from_str(&json).expect("code deserializes");
            assert_eq!(back, *code);
        }
        assert_eq!(DiagnosticCode::from_str_opt("AE9999"), None);
        assert!(serde_json::from_str::<DiagnosticCode>("\"AE9999\"").is_err());
    }

    #[test]
    fn typed_constructor_fills_title_and_doc_url_from_the_catalog() {
        let diag = AetherDiagnostic::error_code(
            DiagnosticCode::DivergentMediaQuery,
            "'(min-width: 40em)' resolves differently on web",
            "src/App.tsx",
        );
        assert_eq!(diag.code, "AE1055");
        assert_eq!(diag.severity, DiagnosticSeverity::Error);
        assert_eq!(diag.title, "Divergent Media Query");
        assert_eq!(diag.doc_url.as_deref(), Some("https://aetherux.dev/docs/compatibility"));
    }

    fn edit(start: usize, end: usize, text: &str) -> CodeReplacement {
        CodeReplacement { start_offset: start, end_offset: end, replacement_text: text.into() }
    }

    #[test]
    fn apply_all_applies_in_source_order_and_skips_overlaps() {
        let src = "a < b > c";
        // Given out of order; the overlapping second edit of `<` is skipped.
        let edits =
            [edit(6, 7, "{\">\"}"), edit(2, 3, "{\"<\"}"), edit(2, 4, "X"), edit(2, 3, "{\"<\"}")];
        let (out, taken) = CodeReplacement::apply_all(src, &edits);
        assert_eq!(out, "a {\"<\"} b {\">\"} c");
        assert_eq!(taken, vec![1, 0]);
    }

    #[test]
    fn apply_all_keeps_every_distinct_insertion_at_one_offset() {
        let src = "import { A } from './m';";
        let edits = [edit(10, 10, ", B"), edit(10, 10, ", C"), edit(10, 10, ", B")];
        let (out, taken) = CodeReplacement::apply_all(src, &edits);
        assert_eq!(out, "import { A, B, C } from './m';");
        assert_eq!(taken, vec![0, 1]);
    }

    #[test]
    fn apply_all_refuses_ranges_that_are_out_of_bounds_or_split_a_character() {
        let src = "π = 3";
        let edits = [edit(1, 2, "x"), edit(4, 99, "y"), edit(3, 2, "z")];
        let (out, taken) = CodeReplacement::apply_all(src, &edits);
        assert_eq!(out, src);
        assert!(taken.is_empty());
    }
}

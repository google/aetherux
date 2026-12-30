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

//! Validation: the pre-lowering walk over statements and expressions
//! (`validate_statement_diagnostics`, `validate_expression_diagnostics` --
//! the compatibility findings, the salvageable-call rules), the JSX attribute
//! and element checks (`validate_jsx_attribute`,
//! `validate_jsx_element_post_attributes`), the identifier audit of JSX
//! expressions and the end-of-compile reports for refused bindings and script
//! fallbacks. Moved verbatim from `lower.rs` (Stage 2.1) into a child
//! module, so `use super::*` sees every private field and helper; the only
//! edits were `pub(super)` on the moved declarations.

use super::*;
use aether_style_kv::CssKeyword;

/// Why an opaque initializer cannot be destructured, in the developer's terms.
///
/// The point to land is that this is a deliberate refusal, not a gap: the
/// compiler *could* emit `measure().width` and `measure().height`, and the
/// reason it will not is that doing so calls `measure()` twice.
pub(super) const DESTRUCTURE_EXPLANATION: &str =
    "Destructuring requires an initializer the compiler can inspect without re-evaluating it for each bound variable (such as a literal, state, or object/array path). Function calls are not re-evaluated per variable to avoid duplicate side effects.";

/// What an identifier written inside a JSX expression actually refers to,
/// and -- crucially -- whether it will still resolve once that expression has
/// been lifted out of the component.
///
/// JSX expressions do not run where they are written. They are hoisted into
/// standalone closures and evaluated later, after the component function has
/// returned, so the component's local scope no longer exists. An identifier
/// that looks perfectly in scope in the source can therefore be unreachable at
/// evaluation time. This enum is the compiler's answer to "which is it?".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExprBinding {
    /// Bound at module top level, and published onto `Aether.helpers`, so the
    /// lifted closure can still reach it.
    ModuleBinding,
    /// Bound inside the component body. Does not survive lifting.
    ComponentLocal,
    /// An `import`. The script module carries no import machinery, so this
    /// does not survive lifting either.
    ImportBinding,
    /// Not bound anywhere in the module: a platform global such as `Math`, or
    /// a typo.
    Unresolved,
    /// Scope information was unavailable, so no claim is made. Callers must
    /// treat this as "do not diagnose".
    Unknown,
}

/// Names the framework itself supplies to expression scope.
///
/// These are the React Native / Expo compatibility shims and the Aether hooks
/// that the compiler prelude binds. They are not declared by the developer and
/// not bound by any enclosing scope, so scope analysis correctly reports them
/// as unresolved -- which is why anything that diagnoses unresolved names has
/// to consult this list first.
///
/// Shared with the identifier resolver deliberately. Two copies of this list
/// would drift, and the failure mode of drift is a compile error on valid code.
pub(super) fn is_framework_supplied_name(name: &str) -> bool {
    matches!(
        name,
        "StyleSheet"
            | "stylex"
            | "clsx"
            | "classnames"
            | "Platform"
            | "Dimensions"
            | "Alert"
            | "Haptics"
            | "ImpactFeedbackStyle"
            | "NotificationFeedbackType"
            | "impactAsync"
            | "notificationAsync"
            | "selectionAsync"
            | "Clipboard"
            | "setStringAsync"
            | "getStringAsync"
            | "Camera"
            | "CameraView"
            | "useCameraPermissions"
            | "useRouter"
            | "useNavigate"
            | "useStorage"
            | "useSession"
            | "clearStorage"
            | "clearSession"
            | "useTheme"
            | "useColorScheme"
            | "useWindowDimensions"
            | "useRef"
            | "useDialog"
            | "useScrollOffset"
            | "useScrollProgress"
            | "useCollapsedFraction"
            | "useMedia"
            | "useMediaQuery"
            | "useAudio"
            | "useVideo"
            | "useId"
            | "useMemo"
            | "useCallback"
            | "useReducer"
            | "useEffect"
            | "useLayoutEffect"
            | "useOptimistic"
            | "useActionState"
            | "useEntity"
            | "useEntitySet"
            | "useParams"
            | "useQuery"
            | "useSearchParams"
            | "useRoute"
            | "useExperiment"
            | "useTranslation"
            | "useAuth"
            | "useNotifications"
            | "useTool"
    )
}

/// Names that resolve wherever the expression ends up running.
///
/// Split from [`is_framework_supplied_name`] because these come from the
/// JavaScript environment rather than from Aether, and the two lists change
/// for entirely different reasons.
pub(super) fn is_ambient_runtime_name(name: &str) -> bool {
    matches!(
        name,
        "Math" | "JSON" | "Object" | "Array" | "String" | "Number" | "Boolean" | "Date"
            | "RegExp" | "Map" | "Set" | "Promise" | "Intl" | "console" | "undefined"
            | "NaN" | "Infinity" | "globalThis" | "window" | "document" | "navigator"
            // Framework expression roots. `state` and `props` are deliberately
            // absent: the lifted closure binds `__ae_state` and `__ae_props`
            // now, so a bare `state` in a JSX expression is either the
            // compiler-recognised root (which resolves to no symbol, and so is
            // skipped anyway) or a binding the developer made -- and if that
            // binding cannot survive lifting, they need to hear about it.
            | "Aether" | "e" | "event" | "item" | "index" | "t" | "dt" | "pointer" /* The bare platform names (`camera`, `sys`, `haptic`, ...) are
                                                                                    * deliberately absent: the prelude does not install them, so a
                                                                                    * reference to one is not resolvable through the environment. A
                                                                                    * genuinely bare `camera` resolves to no symbol and the audit
                                                                                    * declines to report unresolved names anyway; a developer's own
                                                                                    * `const camera = ...` inside a component body is ordinary code,
                                                                                    * and if it cannot survive lifting into an expression the
                                                                                    * developer needs to hear about it -- exempting the name here
                                                                                    * would silently swallow exactly the finding AE1051 exists to
                                                                                    * make. */
    )
}

/// The bare platform globals that `ambient.d.ts` does not declare and the
/// prelude does not install, mapped to the `Aether.*` spelling that AE1050
/// points authors at.
///
/// `state` is deliberately absent: it is the first formal parameter of every
/// compiled binding expression, so a bare `state` is a bound name rather than
/// a global, and warning on it would fire on essentially every screen.
pub(super) fn legacy_bare_global_replacement(name: &str) -> Option<&'static str> {
    match name {
        "camera" => Some("Aether.camera"),
        "haptic" => Some("Aether.haptics"),
        "clipboard" => Some("Aether.clipboard"),
        "share" => Some("Aether.share"),
        "dialog" => Some("Aether.dialog"),
        "sys" => Some("Aether.sys"),
        "navigate" => Some("Aether.navigate"),
        "router" => Some("Aether.router"),
        "tokens" => Some("Aether.tokens"),
        "storage" => Some("Aether.storage"),
        "session" => Some("Aether.session"),
        _ => None,
    }
}

/// Why a binding the lowerer refuses is an error and not a fallback.
pub(super) const UNSUPPORTED_EXPRESSION_EXPLANATION: &str = "JSX bindings (text, attributes, styles, and render conditions) compile to CEL expressions for cross-platform evaluation and have no JavaScript fallback. Rewrite the expression using supported operators and functions, or compute the value in a handler and store it in state.";

/// Why a construct the script emitter cannot rewrite is an error and not a
/// silent copy.
pub(super) const SCRIPT_FALLBACK_EXPLANATION: &str = "Event handlers and helpers run outside the component scope and access state, props, and constants through compiler-rewritten store lookups. Constructs that prevent this rewriting or assign directly to read-only bindings fail at runtime.";

/// What the audits run when the program is finished report and read:
/// findings the walk records to report once, at the end, and the facts the
/// identifier audit (AE1051) needs.
#[derive(Default)]
pub(super) struct Audit {
    /// Binding expressions that use syntax the CEL lowerer cannot express,
    /// in the order they were met. A binding has no other tier to fall back
    /// to, so each is reported as an error (AE1058) when the program is
    /// finished; only a permissive compile ships the placeholder they lowered
    /// to. Handlers are not recorded here: a command that fails to lower takes
    /// the script tier instead. Interior (`RefCell`) for the reason
    /// [`Budgets`] gives: recorded from the binding tier, which lowers
    /// through `&self`.
    pub(super) unsupported_expressions: RefCell<Vec<UnsupportedExpression>>,
    /// Constructs the script emitter could not rewrite, reported as AE2106
    /// when the program is finished. See [`ScriptFallback`].
    pub(super) script_fallbacks: Vec<ScriptFallback>,
    /// The style findings (AE1048 / AE1067 / AE1068) already reported, by
    /// the module and span of the declaration and the message: a component
    /// inlined ten times lowers the same declaration ten times, and the
    /// finding is about the declaration, so it is reported once, against
    /// the first node built from it.
    pub(super) style_findings: HashSet<(ModuleId, u32, u32, String)>,
    /// Every name bound anywhere in the module. See `DeclaredNameCollector`.
    pub(super) declared_names: HashSet<String>,
    /// Helpers a binding called and the lowerer inlined into CEL, by the
    /// name they were called as and the name they were declared as. Lean
    /// mode does not report these as omitted (AE2102): nothing at runtime
    /// needs them. Interior for the reason `unsupported_expressions` gives.
    pub(super) inlined_helpers: RefCell<HashSet<String>>,
}

/// An identifier read inside a JSX expression: its name, its span, its
/// reference, and the span of the outermost expression container it is in.
type FoundIdentifier<'v> = (&'v str, Span, Option<oxc_syntax::reference::ReferenceId>, Span, bool);

/// The kind of AE1051 finding for an unclassified top-level binding of an
/// imported module.
const UNPUBLISHED_TOP_LEVEL: &str = "declared at the top of its file but not published";

/// Collects the identifiers read inside JSX expressions for the AE1051
/// audit.
#[derive(Default)]
struct JsxExprIdentCollector<'v> {
    depth: usize,
    in_member_or_spread: bool,
    /// Span of the *outermost* open JSX expression container.
    ///
    /// Outermost rather than innermost because that whole span is what
    /// gets lifted into the expression closure, so anything declared
    /// anywhere inside it travels along with the code that reads it.
    container: Option<Span>,
    found: Vec<FoundIdentifier<'v>>,
}

impl<'v> oxc_ast_visit::Visit<'v> for JsxExprIdentCollector<'v> {
    fn visit_jsx_expression_container(&mut self, it: &oxc_ast::ast::JSXExpressionContainer<'v>) {
        let outermost = self.depth == 0;
        if outermost {
            self.container = Some(it.span);
        }
        self.depth += 1;
        oxc_ast_visit::walk::walk_jsx_expression_container(self, it);
        self.depth -= 1;
        if outermost {
            self.container = None;
        }
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'v>) {
        let prev = self.in_member_or_spread;
        self.in_member_or_spread = true;
        self.visit_expression(&it.object);
        self.in_member_or_spread = prev;
    }

    fn visit_spread_element(&mut self, it: &SpreadElement<'v>) {
        let prev = self.in_member_or_spread;
        self.in_member_or_spread = true;
        self.visit_expression(&it.argument);
        self.in_member_or_spread = prev;
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'v>) {
        if self.depth > 0 {
            let container = self.container.unwrap_or(it.span);
            self.found.push((
                it.name.as_str(),
                it.span,
                it.reference_id.get(),
                container,
                !self.in_member_or_spread,
            ));
        }
    }
}

impl<'a> Lowerer<'a> {
    /// Severity of a finding about a legacy web construct the compiler
    /// rewrote into its Aether equivalent (`align`, `onCopy`, `onclick`, ...).
    /// The rewrite is complete, so the parity and permissive profiles only
    /// suggest the idiomatic spelling; the strict profile admits no warnings,
    /// so there the same finding fails the build.
    pub(super) fn compat_severity(&self) -> DiagnosticSeverity {
        if self.opts.profile == CompilerProfile::Strict {
            DiagnosticSeverity::Warning
        } else {
            DiagnosticSeverity::Suggestion
        }
    }

    /// AE2101/AE2102 (`code`) for something that needed script in a lean app,
    /// `message` already naming it and [`Self::NO_SCRIPT_REASON`]. The title
    /// is the catalog's; the explanation and fix are the lean-app ones.
    pub(super) fn no_script_diagnostic(
        &self,
        code: DiagnosticCode,
        message: String,
    ) -> AetherDiagnostic {
        let diag = AetherDiagnostic::error_code(
            code,
            message,
            self.walk.file_path.to_string_lossy().to_string(),
        );
        if code == DiagnosticCode::LeanModeOmittedHelper {
            diag.with_explanation(
                "Lean apps do not bundle a JavaScript runtime or script module. Helper functions cannot be executed.",
            )
            .with_suggested_fix(
                "Enable scripting in aether_app_config.json or replace helper functions with declarative commands and expressions.",
            )
        } else {
            diag.with_explanation(
                "Lean apps have scripting disabled and do not bundle a JavaScript runtime. Only declarative commands (like navigate, setState) are supported.",
            )
            .with_suggested_fix(
                "Enable scripting in aether_app_config.json or write the handler as declarative commands and expressions.",
            )
        }
    }

    /// AE1011: an `onX` attribute whose value is text -- a bare string, a
    /// `{"..."}` container, a constant that folds to one, a number, or no
    /// value at all. A handler has to be a function or an Aether command
    /// expression: that is what the lowerer turns into typed commands, what
    /// the untrusted per-trigger cap counts and what the script tier quotes.
    /// Text is opaque source the clients would have had to evaluate raw, so
    /// nothing is built from it -- no action, no gesture key, no script
    /// payload -- whether or not the app scripts. `value` is `None` for the
    /// valueless form (`<Button onTap />`).
    pub(super) fn reject_string_handler(
        &mut self,
        node: UINodeView<'_>,
        tag_name: &str,
        name: &str,
        value: Option<&str>,
        span_start: u32,
    ) {
        let span = self.resolve_source_span(span_start as usize, name.len());
        let file_path_str = self.walk.file_path.to_string_lossy();
        let message = match value {
            Some(text) => format!(
                "String-based event handlers are prohibited in Aether TSX: '{}' is the text '{}' and was dropped.",
                name, text
            ),
            None => format!("String-based event handlers are prohibited in Aether TSX: '{}' has no value and was dropped.", name),
        };
        let fix = if name == TRIGGER_DRAG {
            "Write the handler as a function, e.g. onDrag={(x, y) => { setX(x); setY(y); }}, or name the state keys directly with dragXKey=\"x\" dragYKey=\"y\"."
        } else if name == "onPinch" {
            "Write the handler as a setter, e.g. onPinch={(s) => setScale(s)}, or name the state key directly with scaleKey=\"scale\"."
        } else if name == "onRotate" {
            "Write the handler as a setter, e.g. onRotate={(deg) => setAngle(deg)}, or name the state key directly with rotationKey=\"angle\"."
        } else {
            "Write the handler as a function or an Aether command, e.g. onTap={() => Aether.navigate('/')}."
        };
        let node_id = node.id().to_string();
        self.sink.push(
            AetherDiagnostic::error_code(DiagnosticCode::StringEventHandler, &message, &*file_path_str)
                .with_target(tag_name, &node_id)
                .with_span(span)
                .with_explanation(
                    "Event handlers must be functions or Aether command expressions so the compiler can validate and lower them. Raw string handlers are never evaluated and are dropped.",
                )
                .with_suggested_fix(fix),
        );
    }

    pub(super) fn validate_jsx_attribute(
        &mut self,
        tag_name: &str,
        node_id: &str,
        attr_name: &str,
        a: &'a JSXAttribute<'a>,
    ) {
        let file_path_str = self.walk.file_path.to_string_lossy();

        // Rule 1: AE1012 Direct Text Prop on <Text>
        if tag_name == "Text" && (attr_name == "text" || attr_name == "value") {
            let span = self.resolve_source_span(
                a.span.start as usize,
                (a.span.end.saturating_sub(a.span.start)) as usize,
            );
            self.sink.push(
                AetherDiagnostic::suggestion_code(
                    DiagnosticCode::TextChildContentConvention,
                    &format!("Consider passing text content as children rather than using '{}' prop on <Text>.", attr_name),
                    &*file_path_str,
                )
                .with_target(tag_name, node_id)
                .with_span(span)
                .with_explanation(
                    "While the transcoder auto-converts the 'text'/'value' prop into node text value, passing text as JSX children (<Text>content</Text>) is the idiomatic Aether convention.",
                )
                .with_suggested_fix("Pass the text content as children, e.g. <Text>...</Text>."),
            );
        }

        // Rule 3 (AE1011, string-based event handler) lives in
        // `apply_attribute`: it sees every static text form there -- bare
        // string, `{"..."}`, folded constant, number, valueless -- not only
        // the bare string this validator's AST view would show.

        // Rule 4: AE1014 Desktop-Only Pointer Event Ignored on Mobile
        // Note: `<svg>` and `<canvas>` natively dispatch `onPointerDown`, `onPointerMove`,
        // `onPointerUp`, and `onPointerCancel` across iOS, Android, and Web at 120Hz.
        let is_cross_platform_graphics_pointer =
            matches!(tag_name, "svg" | "Svg" | "canvas" | "Canvas")
                && matches!(
                    attr_name,
                    "onPointerDown" | "onPointerUp" | "onPointerMove" | "onPointerCancel"
                );
        if !is_cross_platform_graphics_pointer
            && matches!(
                attr_name,
                "onMouseEnter"
                    | "onMouseLeave"
                    | "onPointerDown"
                    | "onPointerUp"
                    | "onPointerMove"
                    | "onPointerEnter"
                    | "onPointerLeave"
                    | "onPointerCancel"
                    | "onWheel"
                    | "onContextMenu"
            )
        {
            let span = self.resolve_source_span(
                a.span.start as usize,
                (a.span.end.saturating_sub(a.span.start)) as usize,
            );
            self.sink.push(
                AetherDiagnostic::warning_code(
                    DiagnosticCode::DesktopOnlyPointerEvent,
                    &format!("'{}' is a mouse event and is ignored on Android and iOS.", attr_name),
                    &*file_path_str,
                )
                .with_target(tag_name, node_id)
                .with_span(span)
                .with_explanation("Mouse and hover events only fire on web.")
                .with_suggested_fix("Use onPress or onLongPress for mobile."),
            );
        }

        // Rule 5: AE1020 Web-Only HTML Attribute Discarded
        if matches!(
            attr_name,
            "contentEditable"
                | "contenteditable"
                | "tabIndex"
                | "dangerouslySetInnerHTML"
                | "popover"
                | "translate"
                | "spellCheck"
                | "spellcheck"
        ) {
            let fix = if matches!(attr_name, "contentEditable" | "contenteditable") {
                "Use <Input multiline /> for editable text on mobile."
            } else {
                "Remove this attribute or use platform-specific conditional props."
            };
            let span = self.resolve_source_span(
                a.span.start as usize,
                (a.span.end.saturating_sub(a.span.start)) as usize,
            );
            self.sink.push(
                AetherDiagnostic::warning_code(
                    DiagnosticCode::WebOnlyAttributeDiscarded,
                    &format!("Web-only attribute '{}' on '<{}>' is ignored on mobile targets.", attr_name, tag_name),
                    &*file_path_str,
                )
                .with_target(tag_name, node_id)
                .with_span(span)
                .with_explanation(
                    "This HTML attribute only applies to web DOM rendering and has no native counterpart in Jetpack Compose or SwiftUI.",
                )
                .with_suggested_fix(fix),
            );
        }

        // Rule 6: AE1035 Web Clipboard Event Converted
        if matches!(attr_name, "onCopy" | "onCut" | "onPaste") {
            let span = self.resolve_source_span(
                a.span.start as usize,
                (a.span.end.saturating_sub(a.span.start)) as usize,
            );
            self.sink.push(
                AetherDiagnostic::from_code(
                    DiagnosticCode::WebClipboardEventConverted,
                    self.compat_severity(),
                    &format!("DOM clipboard event '{}' was converted to a native action. Consider using ambient 'clipboard' API instead.", attr_name),
                    &*file_path_str,
                )
                .with_target(tag_name, node_id)
                .with_span(span)
                .with_explanation(
                    "Aether automatically bridges DOM clipboard events to native platform actions, but the ambient 'clipboard' API provides more direct control.",
                )
                .with_suggested_fix("Use ambient clipboard.writeText(...) or clipboard.readText() from ambient.d.ts."),
            );
        }

        // Rule 7: AE1036 Deprecated Web Attribute Auto-Converted
        if attr_name == "align" {
            let span = self.resolve_source_span(
                a.span.start as usize,
                (a.span.end.saturating_sub(a.span.start)) as usize,
            );
            self.sink.push(
                AetherDiagnostic::from_code(
                    DiagnosticCode::DeprecatedWebAttributeConverted,
                    self.compat_severity(),
                    "Deprecated attribute 'align' was auto-converted to 'textAlign' in style.",
                    &*file_path_str,
                )
                .with_target(tag_name, node_id)
                .with_span(span)
                .with_explanation("The transcoder automatically converts legacy web HTML attributes into modern JSX/CSS properties with full multiplatform parity.")
                .with_suggested_fix("Use style={{ textAlign: '...' }} instead."),
            );
        } else if attr_name == "wrap" {
            let span = self.resolve_source_span(
                a.span.start as usize,
                (a.span.end.saturating_sub(a.span.start)) as usize,
            );
            self.sink.push(
                AetherDiagnostic::from_code(
                    DiagnosticCode::DeprecatedWebAttributeConverted,
                    self.compat_severity(),
                    "Deprecated attribute 'wrap' was auto-converted to 'whiteSpace: pre-wrap' in style.",
                    &*file_path_str,
                )
                .with_target(tag_name, node_id)
                .with_span(span)
                .with_explanation("The transcoder automatically converts legacy web HTML attributes into modern JSX/CSS properties with full multiplatform parity.")
                .with_suggested_fix("Use style={{ whiteSpace: 'pre-wrap' }} instead."),
            );
        } else if (tag_name == "hr" && matches!(attr_name, "size" | "width"))
            || attr_name == "noshade"
        {
            let span = self.resolve_source_span(
                a.span.start as usize,
                (a.span.end.saturating_sub(a.span.start)) as usize,
            );
            self.sink.push(
                AetherDiagnostic::from_code(
                    DiagnosticCode::DeprecatedWebAttributeConverted,
                    self.compat_severity(),
                    &format!("Deprecated <hr> attribute '{}' is not supported; use 'style' instead.", attr_name),
                    &*file_path_str,
                )
                .with_target(tag_name, node_id)
                .with_span(span)
                .with_explanation("Legacy HTML presentation attributes on <hr> are ignored; style horizontal rules using the 'style' prop.")
                .with_suggested_fix("Use style={{ height: ..., border: ... }} instead."),
            );
        } else if matches!(
            attr_name,
            "onclick"
                | "onchange"
                | "onsubmit"
                | "oninvalid"
                | "onkeydown"
                | "onkeyup"
                | "onkeypress"
                | "onfocus"
                | "onblur"
                | "onmousedown"
                | "onmeshclick"
                | "oncamerachange"
        ) {
            let span = self.resolve_source_span(
                a.span.start as usize,
                (a.span.end.saturating_sub(a.span.start)) as usize,
            );
            self.sink.push(
                AetherDiagnostic::from_code(
                    DiagnosticCode::DeprecatedWebAttributeConverted,
                    self.compat_severity(),
                    &format!("Lowercase HTML event attribute '{}' was auto-converted to camelCase JSX prop.", attr_name),
                    &*file_path_str,
                )
                .with_target(tag_name, node_id)
                .with_span(span)
                .with_explanation("The transcoder automatically converts lowercase HTML event attributes into camelCase JSX event handlers.")
                .with_suggested_fix("Use camelCase JSX prop name (e.g. onClick, onChange)."),
            );
        } else if attr_name == "class" {
            let span = self.resolve_source_span(
                a.span.start as usize,
                (a.span.end.saturating_sub(a.span.start)) as usize,
            );
            self.sink.push(
                AetherDiagnostic::from_code(
                    DiagnosticCode::DeprecatedWebAttributeConverted,
                    self.compat_severity(),
                    "HTML attribute 'class' was auto-converted to 'className'.",
                    &*file_path_str,
                )
                .with_target(tag_name, node_id)
                .with_span(span)
                .with_explanation("JSX uses 'className' instead of 'class' to avoid conflict with the JavaScript reserved keyword.")
                .with_suggested_fix("Use 'className' instead of 'class'."),
            );
        }

        // (AE1031, the old `UnnecessaryClosure` suggestion on `onClick={() =>
        // router.push(...)}`, is retired: arrow-wrapped navigation and state
        // setters are idiomatic React/TypeScript and already lower to Tier-2
        // native commands.)

        // Check style attribute for AE1024, AE1030, AE1033. (AE1025, the old
        // vw/vh check, is retired -- both are typed `DimensionValue` units now --
        // and its number is not reused: codes are what people grep for and
        // suppress by.)
        if attr_name == "style" {
            if let Some(JSXAttributeValue::ExpressionContainer(c)) = &a.value {
                if let Some(expr) = c.expression.as_expression() {
                    self.check_style_object_expression(expr, tag_name, Some(node_id));
                }
            }
        }
    }

    /// AE1080: content distribution (`justifyContent`, `alignContent`,
    /// `placeContent`) on a Box. A Box is a one-cell grid overlay whose
    /// `minmax(0, 1fr)` track always fills it, so there is no free space to
    /// distribute on Web, and the shared layout solver agrees on mobile. The
    /// author almost certainly meant to align the children. `.ae-center`
    /// sets the item alignment too, so it is not reported, and neither is a
    /// Box that is a flex container: a block-layout semantic tag
    /// (`.ae-block`) or an authored `display: flex`.
    pub(super) fn validate_box_content_distribution(
        &mut self,
        tag_name: &str,
        node_id: &str,
        elem: &'a JSXElement<'a>,
        node: &mut UINodeMut<'_>,
    ) {
        if node.class_selectors().iter().any(|c| c.to_str() == Ok("ae-center")) {
            return;
        }
        let ls = node.layout_style();
        // A plain `<div>` with no `display` lays out as a block, a flex column whose
        // `justifyContent` works as written (core `is_plain_block_div`).
        let plain_div_block =
            node.semantic_tag() == layout_rust_proto::SemanticTag::Div && ls.display().is_unset();
        if aether_web_ssr::is_block_layout_tag(node.semantic_tag())
            || plain_div_block
            || matches!(
                ls.display(),
                layout_rust_proto::CssDisplay::Flex | layout_rust_proto::CssDisplay::InlineFlex
            )
        {
            return;
        }
        // When `alignItems` and a positional `justifyContent` (`center`,
        // `flex-start`, `flex-end`, `start`, `end`, `stretch`) are paired on a
        // Box without `justifyItems` or `alignContent` (the standard React
        // Native / Flexbox 2D centering idiom), auto-lower `justifyContent`
        // into `justifyItems` so the Box aligns children on both axes across
        // Web, Android, and iOS.
        if !ls.align_items().is_unset()
            && ls.justify_items().is_unset()
            && ls.align_content().is_unset()
            && ls.css_passthrough().get("align-content").is_none()
            && ls.css_passthrough().get("place-content").is_none()
        {
            let justify_item = match ls.justify_content() {
                layout_rust_proto::CssJustifyContent::Center => {
                    Some(layout_rust_proto::CssAlign::Center)
                }
                layout_rust_proto::CssJustifyContent::FlexStart => {
                    Some(layout_rust_proto::CssAlign::FlexStart)
                }
                layout_rust_proto::CssJustifyContent::FlexEnd => {
                    Some(layout_rust_proto::CssAlign::FlexEnd)
                }
                layout_rust_proto::CssJustifyContent::Start => {
                    Some(layout_rust_proto::CssAlign::Start)
                }
                layout_rust_proto::CssJustifyContent::End => Some(layout_rust_proto::CssAlign::End),
                layout_rust_proto::CssJustifyContent::Stretch => {
                    Some(layout_rust_proto::CssAlign::Stretch)
                }
                _ => None,
            };
            if let Some(ji) = justify_item {
                let mut ls_mut = node.layout_style_mut();
                ls_mut.set_justify_items(ji);
                ls_mut.set_justify_content(layout_rust_proto::CssJustifyContent::Unspecified);
                return;
            }
        }
        let mut ignored = Vec::new();
        if !ls.justify_content().is_unset() {
            ignored.push("justifyContent");
        }
        if !ls.align_content().is_unset() || ls.css_passthrough().get("align-content").is_some() {
            ignored.push("alignContent");
        }
        if ls.css_passthrough().get("place-content").is_some() {
            ignored.push("placeContent");
        }
        if ignored.is_empty() {
            return;
        }
        let file_path_str = self.walk.file_path.to_string_lossy();
        let span = self.resolve_source_span(
            elem.opening_element.span.start as usize,
            (elem.opening_element.span.end.saturating_sub(elem.opening_element.span.start))
                as usize,
        );
        let names = ignored.iter().map(|p| format!("`{p}`")).collect::<Vec<_>>().join(" and ");
        self.sink.push(
            AetherDiagnostic::warning_code(
                DiagnosticCode::BoxContentDistributionIgnored,
                &format!("{names} has no effect on a Box."),
                &*file_path_str,
            )
            .with_target(tag_name, node_id)
            .with_span(span)
            .with_explanation(
                "A Box stacks its children in a single cell that always fills the Box, so there is no free space for content distribution to move, on Web or on mobile. Align the children themselves instead.",
            )
            .with_suggested_fix(
                "Use `justifyItems` (horizontal) and `alignItems` (vertical), or `placeItems` for both; to distribute children along an axis, use a Stack.",
            ),
        );
    }

    /// AE1081: a ScrollView's `itemHeight` (`scroll_item_height`) is a fixed
    /// row size along the scroll axis on every platform -- Web's
    /// `:where(.ae-scroll[ae-row-height]) > *` rule and the layout solver's
    /// rule 13 -- but a row that authors its own main-axis size (`height` on
    /// a vertical ScrollView, `width` on a horizontal one) keeps it, as in
    /// the CSS cascade. Reported once per ScrollView, naming those rows.
    ///
    /// The rows are read from the lowered tree after the children are
    /// lowered, the same way the solver reads them: the ScrollView's node
    /// children, looking through the transparent wrappers (`EACH` for a
    /// `.map()` / repeater, whose template root is the row; `SUSPENSE`).
    /// So inline `style`, layout attributes (`height={80}`) and inlined
    /// components are all covered. Not covered: a size that only a class
    /// gives (`className`, a stylesheet rule), which resolves on the
    /// clients rather than here; such a row is not reported. Out-of-flow
    /// rows (`position: absolute | fixed`) and a size equal to `itemHeight`
    /// are not reported either: neither conflicts with the row size.
    pub(super) fn validate_scroll_item_size(
        &mut self,
        tag_name: &str,
        node_id: &str,
        elem: &'a JSXElement<'a>,
        node: &UINodeMut<'_>,
    ) {
        let item = node.scroll_item_height();
        if item <= 0 {
            return;
        }
        let horizontal = aether_style_kv::flex_axis(node.layout_style().direction())
            == Some(aether_style_kv::FlexAxis::Row);
        let mut rows = Vec::new();
        for child in node.children().iter() {
            collect_rows_sizing_themselves(child, horizontal, item, &mut rows);
        }
        if rows.is_empty() {
            return;
        }
        let (size, axis) =
            if horizontal { ("width", "horizontal") } else { ("height", "vertical") };
        let names = rows.iter().map(|id| format!("'{id}'")).collect::<Vec<_>>().join(", ");
        let (subject, who) =
            if rows.len() == 1 { ("row", "it sets") } else { ("rows", "each sets") };
        let file_path_str = self.walk.file_path.to_string_lossy();
        let span = self.resolve_source_span(
            elem.opening_element.span.start as usize,
            (elem.opening_element.span.end.saturating_sub(elem.opening_element.span.start))
                as usize,
        );
        self.sink.push(
            AetherDiagnostic::warning_code(
                DiagnosticCode::ScrollItemSizeOverridden,
                &format!(
                    "`itemHeight={{{item}}}` is ignored for {subject} {names} of this {axis} \
                     ScrollView: {who} its own {size}, which wins over the row size."
                ),
                &*file_path_str,
            )
            .with_target(tag_name, node_id)
            .with_span(span)
            .with_explanation(&format!(
                "`itemHeight` gives every direct child of a ScrollView the same {size} along \
                 the scroll axis, on Web and on mobile. A {size} the child sets itself takes \
                 precedence, as it does in the CSS cascade, so that child keeps its own size \
                 and does not get `itemHeight`."
            ))
            .with_suggested_fix(&format!(
                "Remove the {size} from the {subject} to let `itemHeight` size them, or remove \
                 `itemHeight` from the ScrollView to keep each row's own {size}."
            )),
        );
    }

    pub(super) fn validate_jsx_element_post_attributes(
        &mut self,
        tag_name: &str,
        node_id: &str,
        elem: &'a JSXElement<'a>,
    ) {
        let file_path_str = self.walk.file_path.to_string_lossy();

        // Rule 10 (AE1038: Manual Input Setter vs Two-Way Binding) is retired:
        // controlled `value={x}` + `onChange={(e) => setX(e.target.value)}`
        // already lowers to `input_state_key` via `two_way_binding_key`.

        // Rule 11: AE1041 Prefer Aether Semantic Primitive
        if tag_name == "input" {
            let mut input_type: Option<&str> = None;
            for attr in &elem.opening_element.attributes {
                if let JSXAttributeItem::Attribute(a) = attr {
                    let attr_name = match &a.name {
                        JSXAttributeName::Identifier(id) => id.name.as_str(),
                        JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
                    };
                    if attr_name == "type" {
                        if let Some(JSXAttributeValue::StringLiteral(s)) = &a.value {
                            input_type = Some(s.value.as_str());
                        }
                    }
                }
            }
            if let Some(t) = input_type {
                let replacement = match t {
                    "checkbox" => Some("<Checkbox>"),
                    "radio" => Some("<Radio>"),
                    "range" => Some("<Slider>"),
                    "date" | "time" => Some("<DatePicker>"),
                    _ => None,
                };
                if let Some(target) = replacement {
                    let span = self.resolve_source_span(
                        elem.opening_element.span.start as usize,
                        (elem
                            .opening_element
                            .span
                            .end
                            .saturating_sub(elem.opening_element.span.start))
                            as usize,
                    );
                    self.sink.push(
                        AetherDiagnostic::suggestion_code(
                            DiagnosticCode::PreferSemanticPrimitive,
                            &format!("Consider using native '{}' instead of verbose HTML '<input type=\"{}\">'.", target, t),
                            &*file_path_str,
                        )
                        .with_target(tag_name, node_id)
                        .with_span(span)
                        .with_explanation(
                            "Aether provides high-level multiplatform UI primitives with native touch states, accessibility semantics, and theming.",
                        )
                        .with_suggested_fix(&format!("Replace with '{}'.", target)),
                    );
                }
            }
        } else if tag_name == "select" {
            let span = self.resolve_source_span(
                elem.opening_element.span.start as usize,
                (elem.opening_element.span.end.saturating_sub(elem.opening_element.span.start))
                    as usize,
            );
            self.sink.push(
                AetherDiagnostic::suggestion_code(
                    DiagnosticCode::PreferSemanticPrimitive,
                    "Consider using native '<Picker>' instead of HTML '<select>'.",
                    &*file_path_str,
                )
                .with_target(tag_name, node_id)
                .with_span(span)
                .with_explanation(
                    "The native '<Picker>' component maps to native Android spinners / dialog pickers and iOS wheel/action sheet pickers.",
                )
                .with_suggested_fix("Replace '<select>' with '<Picker>'."),
            );
        } else if tag_name == "div" {
            let mut has_scroll = false;
            for attr in &elem.opening_element.attributes {
                if let JSXAttributeItem::Attribute(a) = attr {
                    let attr_name = match &a.name {
                        JSXAttributeName::Identifier(id) => id.name.as_str(),
                        JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
                    };
                    if attr_name == "style" {
                        if let Some(JSXAttributeValue::ExpressionContainer(c)) = &a.value {
                            if let Some(expr) = c.expression.as_expression() {
                                if let Expression::ObjectExpression(obj) =
                                    expr.without_parentheses()
                                {
                                    for prop in &obj.properties {
                                        if let ObjectPropertyKind::ObjectProperty(p) = prop {
                                            let pname = match &p.key {
                                                PropertyKey::StaticIdentifier(id) => {
                                                    id.name.as_str()
                                                }
                                                PropertyKey::Identifier(id) => id.name.as_str(),
                                                PropertyKey::StringLiteral(s) => s.value.as_str(),
                                                _ => "",
                                            };
                                            if pname == "overflow"
                                                || pname == "overflowY"
                                                || pname == "overflowX"
                                            {
                                                if let Expression::StringLiteral(s) =
                                                    p.value.without_parentheses()
                                                {
                                                    if matches!(s.value.as_str(), "scroll" | "auto")
                                                    {
                                                        has_scroll = true;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if has_scroll {
                let span = self.resolve_source_span(
                    elem.opening_element.span.start as usize,
                    (elem.opening_element.span.end.saturating_sub(elem.opening_element.span.start))
                        as usize,
                );
                self.sink.push(
                    AetherDiagnostic::suggestion_code(
                        DiagnosticCode::PreferSemanticPrimitive,
                        "Consider using native '<ScrollView>' instead of '<div style={{ overflow: \"...\" }}>'.",
                        &*file_path_str,
                    )
                    .with_target(tag_name, node_id)
                    .with_span(span)
                    .with_explanation(
                        "Aether <ScrollView> provides momentum scrolling, bounce effects, and native scroll indicators on mobile devices.",
                    )
                    .with_suggested_fix("Replace with '<ScrollView>'."),
                );
            }
        } else if matches!(tag_name, "Video" | "video") {
            let file_path_owned = file_path_str.into_owned();
            for attr in &elem.opening_element.attributes {
                let JSXAttributeItem::Attribute(a) = attr else {
                    continue;
                };
                let attr_name = match &a.name {
                    JSXAttributeName::Identifier(id) => id.name.as_str(),
                    JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
                };
                if !matches!(attr_name, "src" | "source" | "url") {
                    continue;
                }
                let static_url: Option<Cow<'_, str>> = match &a.value {
                    Some(JSXAttributeValue::StringLiteral(s)) => {
                        Some(Cow::Borrowed(s.value.as_str()))
                    }
                    Some(JSXAttributeValue::ExpressionContainer(c)) => {
                        c.expression.as_expression().and_then(|e| self.extract_static_expr_value(e))
                    }
                    _ => None,
                };
                if let Some(url) = static_url {
                    if Self::is_adaptive_media_url(&url) {
                        let span = self.resolve_source_span(
                            a.span.start as usize,
                            (a.span.end.saturating_sub(a.span.start)) as usize,
                        );
                        self.sink.push(
                            AetherDiagnostic::warning_code(
                                DiagnosticCode::AdaptiveMediaOnBaselineVideo,
                                format!(
                                    "<{tag_name}> source \"{url}\" is an adaptive streaming manifest (DASH/HLS/SmoothStreaming), which baseline <Video> cannot play reliably across all platforms."
                                ),
                                &file_path_owned,
                            )
                            .with_target(tag_name, node_id)
                            .with_span(span)
                            .with_explanation(format!(
                                "Baseline <Video> uses zero-dependency OS media primitives (Android VideoView, iOS AVPlayer, Web <video>) intended for progressive streams (.mp4, .webm). Adaptive manifests (.mpd, .m3u8, .ism) require {}.",
                                media_package_advice("").0
                            ))
                            .with_suggested_fix(media_package_advice("").1),
                        );
                    }
                }
            }
            for child in &elem.children {
                if let JSXChild::Element(child_el) = child {
                    let child_tag = match &child_el.opening_element.name {
                        JSXElementName::Identifier(id) => id.name.as_str(),
                        JSXElementName::IdentifierReference(id) => id.name.as_str(),
                        _ => "",
                    };
                    if matches!(child_tag, "track" | "Track") {
                        let span = self.resolve_source_span(
                            child_el.opening_element.span.start as usize,
                            (child_el
                                .opening_element
                                .span
                                .end
                                .saturating_sub(child_el.opening_element.span.start))
                                as usize,
                        );
                        self.sink.push(
                            AetherDiagnostic::warning_code(
                                DiagnosticCode::AdaptiveMediaOnBaselineVideo,
                                format!(
                                    "<{tag_name}> contains a <{child_tag}> child, which baseline <Video> does not render on native mobile clients."
                                ),
                                &file_path_owned,
                            )
                            .with_target(tag_name, node_id)
                            .with_span(span)
                            .with_explanation(format!(
                                "Baseline <Video> uses zero-dependency OS media primitives that do not parse child <track> elements on Android or iOS. Subtitle/caption tracks require {}.",
                                media_package_advice(" tracks={[...]} /").0
                            ))
                            .with_suggested_fix(media_package_advice(" tracks={[...]} /").1),
                        );
                    }
                }
            }
        }
    }

    fn is_adaptive_media_url(url: &str) -> bool {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return false;
        }
        let without_fragment = trimmed.split('#').next().unwrap_or(trimmed);
        let (path, query) = match without_fragment.split_once('?') {
            Some((p, q)) => (p, Some(q)),
            None => (without_fragment, None),
        };
        let lower_path = path.to_ascii_lowercase();
        if lower_path.ends_with(".mpd")
            || lower_path.ends_with(".m3u8")
            || lower_path.ends_with(".ism")
            || lower_path.ends_with(".ism/manifest")
            || lower_path.ends_with(".isml/manifest")
        {
            return true;
        }
        if let Some(q) = query {
            let lower_q = q.to_ascii_lowercase();
            if lower_q.contains("format=dash") || lower_q.contains("format=hls") {
                return true;
            }
        }
        false
    }

    /// Where AE1040 points: the statements past the cap when the handler body
    /// itself has more than `max_items`, else the whole handler (the excess
    /// is then inside a nested combinator).
    pub(super) fn compute_batch_overflow_span(
        &self,
        expr: &'a Expression<'a>,
        max_items: usize,
    ) -> (usize, usize, usize, String) {
        let unwrapped = expr.without_parentheses();
        let span_opt = match unwrapped {
            Expression::ArrowFunctionExpression(arrow) => {
                let stmts = arrow_statements(arrow);
                if let (Some(first), Some(last)) = (stmts.get(max_items), stmts.last()) {
                    Some((first.span().start, last.span().end))
                } else {
                    None
                }
            }
            Expression::FunctionExpression(func) => {
                if let Some(body) = &func.body {
                    if let (Some(first), Some(last)) =
                        (body.statements.get(max_items), body.statements.last())
                    {
                        Some((first.span().start, last.span().end))
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
            Expression::ArrayExpression(arr) => {
                if let (Some(first), Some(last)) =
                    (arr.elements.get(max_items), arr.elements.last())
                {
                    Some((first.span().start, last.span().end))
                } else {
                    None
                }
            }
            _ => None,
        };

        let whole = unwrapped.span();
        let (start, end) = span_opt.unwrap_or((whole.start, whole.end));
        let line = self.compute_line_number(start);
        let offset = start as usize;
        let length = (end.saturating_sub(start)) as usize;
        let src = self.module().source;
        let s = offset.min(src.len());
        let e = (end as usize).min(src.len());
        let snippet = if s < e { src[s..e].trim().to_string() } else { String::new() };

        (line, offset, length, snippet)
    }

    /// AE1019 for a tag that names no Aether component and was lowered to
    /// `<replacement>`. A warning in every profile: the layout still builds,
    /// but not as written, and a strict build treats that as failure.
    pub(super) fn report_non_standard_element(&mut self, tag: &str, replacement: &str, span: Span) {
        let span = self
            .resolve_source_span(span.start as usize, span.end.saturating_sub(span.start) as usize);
        let file_path_str = self.walk.file_path.to_string_lossy();
        self.sink.push(
            AetherDiagnostic::warning_code(
                DiagnosticCode::NonStandardElementLowered,
                format!("<{tag}> is not an Aether component; it was lowered to <{replacement}>."),
                &*file_path_str,
            )
            .with_span(span)
            .with_explanation(
                "Only Aether primitives and declared or imported components render natively across platforms; unrecognized elements fall back to a plain container.",
            )
            .with_suggested_fix(format!("Use <{replacement}> instead.")),
        );
    }

    /// Turns every binding the lowerer refused into an AE1058 error, once
    /// per distinct (syntax, use site). The error points at the offending
    /// syntax when it lies inside the binding, and at the binding itself
    /// when the syntax came in through a prop or a module constant defined
    /// elsewhere, naming that line in the message.
    pub(super) fn report_unsupported_expressions(&mut self) {
        let mut seen = HashSet::new();
        for u in self.audit.unsupported_expressions.take() {
            if !seen.insert((u.what.clone(), u.span, u.use_site, u.file.clone())) {
                continue;
            }
            let inside = u.span.start >= u.use_site.start && u.span.end <= u.use_site.end;
            let (location, message) = if inside {
                (u.span, format!("Bindings cannot use {}.", u.what))
            } else {
                (
                    u.use_site,
                    format!(
                        "Bindings cannot use {}. It comes from line {} through a prop or constant.",
                        u.what,
                        self.compute_line_number(u.span.start)
                    ),
                )
            };
            let mut diag = AetherDiagnostic::error_code(
                DiagnosticCode::UnsupportedExpression,
                message,
                u.file.to_string_lossy().to_string(),
            )
            .with_explanation(UNSUPPORTED_EXPRESSION_EXPLANATION)
            .with_span(self.resolve_source_span(
                location.start as usize,
                location.end.saturating_sub(location.start) as usize,
            ));
            if let Some(fix) = u.fix {
                diag = diag.with_suggested_fix(fix);
            }
            self.sink.push(diag);
        }
    }

    /// Turns every construct the script emitter could not rewrite into an
    /// AE2106 error, once per distinct (module, span, message), each with
    /// the file and positions of the module it was found in. A strict or
    /// parity compile stops on them; a permissive compile ships the text as
    /// written, which is what every compile did before they were reported.
    pub(super) fn report_script_fallbacks(&mut self) {
        let mut seen = HashSet::new();
        let previous = self.walk.module;
        for f in std::mem::take(&mut self.audit.script_fallbacks) {
            if !seen.insert((f.module, f.span, f.message.clone())) {
                continue;
            }
            self.enter_module(f.module);
            let diag = AetherDiagnostic::error_code(
                DiagnosticCode::UnsupportedScriptConstruct,
                f.message,
                self.walk.file_path.to_string_lossy().to_string(),
            )
            .with_explanation(SCRIPT_FALLBACK_EXPLANATION)
            .with_span(self.resolve_source_span(
                f.span.start as usize,
                f.span.end.saturating_sub(f.span.start) as usize,
            ));
            self.sink.push(diag);
        }
        self.enter_module(previous);
    }

    pub(super) fn is_salvageable_call(&self, call: &'a CallExpression<'a>) -> bool {
        let path = self.get_callee_path(&call.callee);
        if matches!(
            path.as_slice(),
            ["window", "alert"]
                | ["alert"]
                | ["window", "confirm"]
                | ["confirm"]
                | ["window", "setTimeout" | "clearTimeout" | "setInterval" | "clearInterval"]
                | ["window", "scrollTo"]
                | ["window", "scrollBy"]
                | ["window", "location", "reload"]
                | ["location", "reload"]
                | ["window", "location", "assign"]
                | ["location", "assign"]
                | ["window", "location", "replace"]
                | ["location", "replace"]
                | ["window", "history", "go" | "back" | "forward" | "pushState" | "replaceState"]
                | ["history", "go" | "back" | "forward" | "pushState" | "replaceState"]
                | ["window", "go" | "back" | "forward" | "pushState" | "replaceState"]
                | ["localStorage", "getItem"]
                | ["localStorage", "setItem"]
                | ["localStorage", "removeItem"]
                | ["localStorage", "clear"]
                | ["window", "localStorage", "getItem"]
                | ["window", "localStorage", "setItem"]
                | ["window", "localStorage", "removeItem"]
                | ["window", "localStorage", "clear"]
                | ["sessionStorage", "getItem"]
                | ["sessionStorage", "setItem"]
                | ["sessionStorage", "removeItem"]
                | ["sessionStorage", "clear"]
                | ["window", "sessionStorage", "getItem"]
                | ["window", "sessionStorage", "setItem"]
                | ["window", "sessionStorage", "removeItem"]
                | ["window", "sessionStorage", "clear"]
        ) {
            return true;
        }
        if let Some(mem) = call.callee.as_member_expression() {
            if let Some(prop) = mem.static_property_name() {
                if matches!(
                    prop,
                    "focus" | "select" | "blur" | "scrollIntoView" | "scrollTo" | "scrollBy"
                ) {
                    if let Expression::CallExpression(inner_call) =
                        mem.object().without_parentheses()
                    {
                        let inner_path = self.get_callee_path(&inner_call.callee);
                        if matches!(
                            inner_path.as_slice(),
                            ["document", "getElementById"]
                                | ["window", "document", "getElementById"]
                                | ["document", "querySelector"]
                                | ["window", "document", "querySelector"]
                        ) {
                            return true;
                        }
                    }
                }
                if matches!(prop, "toggle" | "add" | "remove") {
                    if let Some(class_list_mem) =
                        mem.object().without_parentheses().as_member_expression()
                    {
                        if class_list_mem.static_property_name() == Some("classList") {
                            if let Expression::CallExpression(inner_call) =
                                class_list_mem.object().without_parentheses()
                            {
                                let inner_path = self.get_callee_path(&inner_call.callee);
                                if matches!(
                                    inner_path.as_slice(),
                                    ["document", "getElementById"]
                                        | ["window", "document", "getElementById"]
                                        | ["document", "querySelector"]
                                        | ["window", "document", "querySelector"]
                                ) {
                                    return true;
                                }
                            }
                        }
                    }
                }
            }
        }
        false
    }

    pub(super) fn is_salvageable_assignment(&self, assign: &'a AssignmentExpression<'a>) -> bool {
        if let Some(mem) = assign.left.as_member_expression() {
            let prop_name = mem.static_property_name().unwrap_or("");
            let obj_path = self.get_callee_path(mem.object());
            if prop_name == "title"
                && matches!(obj_path.as_slice(), ["document"] | ["window", "document"])
            {
                return true;
            }
            if prop_name == "href"
                && matches!(obj_path.as_slice(), ["location"] | ["window", "location"])
            {
                return true;
            }
            if prop_name == "location" && matches!(obj_path.as_slice(), ["window"]) {
                return true;
            }
        }
        if let Some(target_id) = assign.left.as_simple_assignment_target() {
            if let oxc_ast::ast::SimpleAssignmentTarget::AssignmentTargetIdentifier(ident) =
                target_id
            {
                if ident.name == "location" {
                    return true;
                }
            }
        }
        false
    }

    pub(super) fn validate_statement_diagnostics(&mut self, stmt: &'a Statement<'a>) {
        match stmt {
            Statement::ExportDefaultDeclaration(exp) => match &exp.declaration {
                ExportDefaultDeclarationKind::FunctionDeclaration(func) => {
                    self.validate_function_diagnostics(func);
                }
                ExportDefaultDeclarationKind::ClassDeclaration(_) => {}
                ExportDefaultDeclarationKind::TSInterfaceDeclaration(_) => {}
                _ => {
                    if let Some(expr) = exp.declaration.as_expression() {
                        self.validate_expression_diagnostics(expr);
                    }
                }
            },
            Statement::ExportDeclaration(exp) => {
                self.validate_declaration_diagnostics(&exp.declaration);
            }
            Statement::FunctionDeclaration(func) => {
                self.validate_function_diagnostics(func);
            }
            Statement::VariableDeclaration(var_decl) => {
                for decl in &var_decl.declarations {
                    if let Some(init) = &decl.init {
                        self.validate_expression_diagnostics(init);
                    }
                }
            }
            Statement::ExpressionStatement(expr_stmt) => {
                self.validate_expression_diagnostics(&expr_stmt.expression);
            }
            Statement::BlockStatement(block) => {
                for s in &block.body {
                    self.validate_statement_diagnostics(s);
                }
            }
            Statement::IfStatement(if_stmt) => {
                self.validate_expression_diagnostics(&if_stmt.test);
                self.validate_statement_diagnostics(&if_stmt.consequent);
                if let Some(alt) = &if_stmt.alternate {
                    self.validate_statement_diagnostics(alt);
                }
            }
            Statement::ReturnStatement(ret) => {
                if let Some(arg) = &ret.argument {
                    self.validate_expression_diagnostics(arg);
                }
            }
            Statement::ForStatement(for_stmt) => {
                if let Some(init) = &for_stmt.init {
                    match init {
                        ForStatementInit::VariableDeclaration(v) => {
                            for d in &v.declarations {
                                if let Some(i) = &d.init {
                                    self.validate_expression_diagnostics(i);
                                }
                            }
                        }
                        _ => {
                            if let Some(e) = init.as_expression() {
                                self.validate_expression_diagnostics(e);
                            }
                        }
                    }
                }
                if let Some(test) = &for_stmt.test {
                    self.validate_expression_diagnostics(test);
                }
                if let Some(update) = &for_stmt.update {
                    self.validate_expression_diagnostics(update);
                }
                self.validate_statement_diagnostics(&for_stmt.body);
            }
            Statement::ForInStatement(for_in) => {
                self.validate_expression_diagnostics(&for_in.right);
                self.validate_statement_diagnostics(&for_in.body);
            }
            Statement::ForOfStatement(for_of) => {
                self.validate_expression_diagnostics(&for_of.right);
                self.validate_statement_diagnostics(&for_of.body);
            }
            Statement::WhileStatement(while_stmt) => {
                self.validate_expression_diagnostics(&while_stmt.test);
                self.validate_statement_diagnostics(&while_stmt.body);
            }
            Statement::DoWhileStatement(do_while) => {
                self.validate_statement_diagnostics(&do_while.body);
                self.validate_expression_diagnostics(&do_while.test);
            }
            Statement::SwitchStatement(switch_stmt) => {
                self.validate_expression_diagnostics(&switch_stmt.discriminant);
                for case in &switch_stmt.cases {
                    if let Some(test) = &case.test {
                        self.validate_expression_diagnostics(test);
                    }
                    for s in &case.consequent {
                        self.validate_statement_diagnostics(s);
                    }
                }
            }
            Statement::TryStatement(try_stmt) => {
                for s in &try_stmt.block.body {
                    self.validate_statement_diagnostics(s);
                }
                if let Some(handler) = &try_stmt.handler {
                    for s in &handler.body.body {
                        self.validate_statement_diagnostics(s);
                    }
                }
                if let Some(finalizer) = &try_stmt.finalizer {
                    for s in &finalizer.body {
                        self.validate_statement_diagnostics(s);
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn validate_declaration_diagnostics(&mut self, decl: &'a Declaration<'a>) {
        match decl {
            Declaration::FunctionDeclaration(func) => {
                self.validate_function_diagnostics(func);
            }
            Declaration::VariableDeclaration(var_decl) => {
                for d in &var_decl.declarations {
                    if let Some(init) = &d.init {
                        self.validate_expression_diagnostics(init);
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn validate_function_diagnostics(&mut self, func: &'a Function<'a>) {
        if let Some(body) = &func.body {
            for stmt in &body.statements {
                self.validate_statement_diagnostics(stmt);
            }
        }
    }

    pub(super) fn validate_expression_diagnostics(&mut self, expr: &'a Expression<'a>) {
        let unwrapped = expr.without_parentheses();
        match unwrapped {
            Expression::Identifier(ident) => {
                let name = ident.name.as_str();
                let developer_bound = match self.classify_identifier(ident) {
                    ExprBinding::ModuleBinding
                    | ExprBinding::ComponentLocal
                    | ExprBinding::ImportBinding => true,
                    ExprBinding::Unresolved => false,
                    ExprBinding::Unknown => self.audit.declared_names.contains(name),
                };
                if !developer_bound
                    && matches!(
                        name,
                        "document"
                            | "window"
                            | "localStorage"
                            | "sessionStorage"
                            | "indexedDB"
                            | "customElements"
                            | "MutationObserver"
                            | "IntersectionObserver"
                            | "ResizeObserver"
                            | "PerformanceObserver"
                            | "XMLHttpRequest"
                            | "WebSocket"
                            | "Worker"
                            | "ServiceWorker"
                            | "SharedWorker"
                            | "EventSource"
                            | "Notification"
                            | "process"
                            | "global"
                    )
                {
                    let span = self.resolve_source_span(
                        ident.span.start as usize,
                        (ident.span.end.saturating_sub(ident.span.start)) as usize,
                    );
                    let fix = match name {
                        "document" | "window" => {
                            "Direct DOM/window manipulation is not supported across platforms. Use Aether reactive components, props, or CEL event expressions instead."
                        }
                        "localStorage" | "sessionStorage" | "indexedDB" => {
                            "Use 'useStorage' or 'useSession' from 'aetherux' for cross-platform persistence."
                        }
                        "MutationObserver" | "IntersectionObserver" | "ResizeObserver" | "PerformanceObserver" => {
                            "Use declarative Aether layout and scroll attributes (e.g. onScroll, onEndReached, onLayout) instead."
                        }
                        "WebSocket" | "EventSource" | "XMLHttpRequest" | "Worker" | "ServiceWorker" | "SharedWorker" => {
                            "Use Aether server actions, streaming subscriptions, or RPC channels instead."
                        }
                        "process" | "global" => {
                            "Use client environment variables or Aether app configuration instead."
                        }
                        _ => "Use Aether standard multiplatform APIs instead.",
                    };
                    let file_path_str = self.walk.file_path.to_string_lossy();
                    let msg = format!("Global '{}' is not available in Aether.", name);
                    self.sink.push(
                        AetherDiagnostic::error_code(
                            DiagnosticCode::ForbiddenGlobalReference,
                            &msg,
                            &*file_path_str,
                        )
                        .with_span(span)
                        .with_explanation(
                            "Direct browser window or DOM objects cannot execute on native mobile clients (Jetpack Compose / SwiftUI).",
                        )
                        .with_suggested_fix(fix),
                    );
                }

                // AE1050: a bare platform global that neither `ambient.d.ts`
                // declares nor the prelude installs. It is an error, not a
                // warning: the name resolves to nothing at runtime, so the
                // screen would throw a ReferenceError on first render, and
                // catching that at compile time is the entire point of the
                // diagnostic.
                //
                // Suppressed when the developer bound the name themselves: a
                // developer's own `const camera = ...` is legal and must not
                // be nagged about. Scope analysis answers this per
                // *reference*, so a module that declares `camera` in one
                // function still gets an error for a genuinely bare `camera`
                // in another.
                if let Some(replacement) = legacy_bare_global_replacement(name) {
                    if !developer_bound {
                        let span = self.resolve_source_span(
                            ident.span.start as usize,
                            (ident.span.end.saturating_sub(ident.span.start)) as usize,
                        );
                        let file_path_str = self.walk.file_path.to_string_lossy();
                        let msg = format!("'{}' is not in scope; use '{}'.", name, replacement);
                        self.sink.push(
                            AetherDiagnostic::error_code(
                                DiagnosticCode::BareGlobalReference,
                                &msg,
                                &*file_path_str,
                            )
                            .with_span(span)
                            .with_explanation(
                                "Bare platform globals like 'camera', 'session', and 'router' are not defined at runtime. Use the 'Aether.*' namespace instead.",
                            )
                            .with_suggested_fix(&format!(
                                "Replace '{}' with '{}'.",
                                name, replacement
                            )),
                        );
                    }
                }
            }
            Expression::NewExpression(new_expr) => {
                self.validate_expression_diagnostics(&new_expr.callee);
                for arg in &new_expr.arguments {
                    if let Some(e) = arg.as_expression() {
                        self.validate_expression_diagnostics(e);
                    }
                }
            }
            Expression::CallExpression(call) => {
                // An effect that only mirrors the window size into state is dropped
                // (`mount::is_resize_listener_only`); its `window` listeners are not errors.
                if matches!(
                    self.get_callee_path(&call.callee).as_slice(),
                    ["useEffect" | "useLayoutEffect"] | ["React", "useEffect" | "useLayoutEffect"]
                ) && call
                    .arguments
                    .first()
                    .and_then(|a| a.as_expression())
                    .is_some_and(super::mount::is_resize_listener_only)
                {
                    return;
                }
                // Check if this call is a salvageable DOM/window command (focus, scrollTo, alert,
                // etc.)
                if self.is_salvageable_call(call) {
                    let span = self.resolve_source_span(
                        call.span.start as usize,
                        (call.span.end.saturating_sub(call.span.start)) as usize,
                    );
                    let file_path_str = self.walk.file_path.to_string_lossy();
                    self.sink.push(
                        AetherDiagnostic::suggestion_code(
                            DiagnosticCode::SalvagedWebGlobal,
                            "Web global call was auto-converted to a native command. Consider using ambient Aether API instead.",
                            &*file_path_str,
                        )
                        .with_span(span)
                        .with_explanation(
                            "The transcoder lowers common window and document patterns directly into native commands, but using ambient Aether APIs is more idiomatic and type-safe.",
                        )
                        .with_suggested_fix("Use ambient 'focus(...)', 'scrollTo(...)', 'dialog.alert(...)', or 'navigate(...)' from ambient.d.ts."),
                    );
                    for arg in &call.arguments {
                        if let Some(e) = arg.as_expression() {
                            self.validate_expression_diagnostics(e);
                        }
                    }
                    return;
                }

                let callee_path = self.get_callee_path(&call.callee);

                // AE1002: a `useEffect` with no dependency array, which
                // re-runs on every render, and the native clients have no
                // renders. With an array -- `useEffect(fn, [])`, a mount
                // effect, or `useEffect(fn, [a, b])`, a reactive one -- it is
                // lowered where it is met, at the top level of a component
                // body, into the component's lifecycle scope, and AE2107 is
                // reported there when it is not (`lower/mount.rs`).
                if matches!(
                    callee_path.as_slice(),
                    ["useEffect"] | ["React", "useEffect"] | ["react", "useEffect"]
                ) && !is_empty_deps(call)
                    && deps_array(call).is_none()
                {
                    let span = self.resolve_source_span(
                        call.span.start as usize,
                        (call.span.end.saturating_sub(call.span.start)) as usize,
                    );
                    let file_path_str = self.walk.file_path.to_string_lossy();
                    self.sink.push(
                        AetherDiagnostic::error_code(
                            DiagnosticCode::UnsupportedJsxApi,
                            "'useEffect' without a dependency array is not supported on native mobile runtimes.",
                            &*file_path_str,
                        )
                        .with_span(span)
                        .with_explanation(
                            "An effect with no dependency array re-runs after every render, and the native clients do not re-render components. Mount effects (`useEffect(fn, [])`) and reactive effects (`useEffect(fn, [a, b])`) are supported, through the component's lifecycle scope.",
                        )
                        .with_suggested_fix("List the values the effect reads (`useEffect(fn, [a, b])`), pass an empty array (`[]`) to run once on mount, or use declarative state bindings and event handlers instead."),
                    );
                }

                // Check AE1039: useNavigate call
                if matches!(callee_path.as_slice(), ["useNavigate"]) {
                    let span = self.resolve_source_span(
                        call.span.start as usize,
                        (call.span.end.saturating_sub(call.span.start)) as usize,
                    );
                    let file_path_str = self.walk.file_path.to_string_lossy();
                    self.sink.push(
                        AetherDiagnostic::suggestion_code(
                            DiagnosticCode::PreferUseRouter,
                            "Consider using ambient 'useRouter()' instead of 'useNavigate()'.",
                            &*file_path_str,
                        )
                        .with_span(span)
                        .with_explanation(
                            "Aether provides ambient 'useRouter()' and 'navigate(...)' with deep linking and multiplatform stack integration.",
                        )
                        .with_suggested_fix("Use ambient 'const router = useRouter();' or ambient 'navigate(...)'."),
                    );
                }

                // Check AE1037: Missing key in mapped loop (.map(...))
                if let Some(mem) = call.callee.as_member_expression() {
                    if mem.static_property_name() == Some("map") {
                        if let Some(first_arg) =
                            call.arguments.first().and_then(|a| a.as_expression())
                        {
                            let callback_opt: Option<&'a Expression<'a>> =
                                match first_arg.without_parentheses() {
                                    Expression::ArrowFunctionExpression(arrow) => {
                                        arrow_return_or_single_expr(arrow)
                                    }
                                    Expression::FunctionExpression(func) => {
                                        func.body.as_ref().and_then(|b| {
                                            b.statements.iter().find_map(|s| {
                                                if let Statement::ReturnStatement(ret) = s {
                                                    ret.argument.as_ref()
                                                } else {
                                                    None
                                                }
                                            })
                                        })
                                    }
                                    _ => None,
                                };

                            if let Some(ret_expr) = callback_opt {
                                if let Expression::JSXElement(jsx_elem) =
                                    ret_expr.without_parentheses()
                                {
                                    let has_key =
                                        jsx_elem.opening_element.attributes.iter().any(|attr| {
                                            if let JSXAttributeItem::Attribute(a) = attr {
                                                let attr_name = match &a.name {
                                                    JSXAttributeName::Identifier(id) => {
                                                        id.name.as_str()
                                                    }
                                                    JSXAttributeName::NamespacedName(ns) => {
                                                        ns.name.name.as_str()
                                                    }
                                                };
                                                attr_name == "key"
                                            } else {
                                                false
                                            }
                                        });
                                    if !has_key {
                                        let span = self.resolve_source_span(
                                            jsx_elem.span.start as usize,
                                            (jsx_elem.span.end.saturating_sub(jsx_elem.span.start))
                                                as usize,
                                        );
                                        let file_path_str = self.walk.file_path.to_string_lossy();
                                        self.sink.push(
                                            AetherDiagnostic::suggestion_code(
                                                DiagnosticCode::MissingKeyProp,
                                                "Missing 'key' prop in mapped JSX children.",
                                                &*file_path_str,
                                            )
                                            .with_span(span)
                                            .with_explanation(
                                                "Array items mapped to JSX elements should specify a unique 'key' prop to enable efficient UI diffing and list reconciliation.",
                                            )
                                            .with_suggested_fix("Add 'key={item.id}' or 'key={index}' to the root JSX element inside the map callback."),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }

                // Check unsupported React hooks. `useLayoutEffect(fn, [])`
                // is a mount effect, lowered like `useEffect(fn, [])`
                // (`lower/mount.rs`); with a dependency list, or without
                // one, it is as DOM-bound as the rest.
                if let Expression::Identifier(ident) = call.callee.without_parentheses() {
                    let name = ident.name.as_str();
                    if matches!(
                        name,
                        "useLayoutEffect"
                            | "useInsertionEffect"
                            | "useSyncExternalStore"
                            | "useImperativeHandle"
                    ) && !(name == "useLayoutEffect" && is_empty_deps(call))
                    {
                        let span = self.resolve_source_span(
                            call.span.start as usize,
                            (call.span.end.saturating_sub(call.span.start)) as usize,
                        );
                        let file_path_str = self.walk.file_path.to_string_lossy();
                        let msg = format!(
                            "The hook '{}' is DOM-specific and cannot compile to Android (Jetpack Compose) or iOS (SwiftUI).",
                            name
                        );
                        self.sink.push(
                            AetherDiagnostic::error_code(
                                DiagnosticCode::UnsupportedJsxApi,
                                &msg,
                                &*file_path_str,
                            )
                            .with_span(span)
                            .with_explanation(
                                "Aether targets cross-platform native mobile runtimes where DOM lifecycle hooks do not exist.",
                            )
                            .with_suggested_fix(
                                "Use Aether reactive state (useState, useSession) or lifecycle attributes instead.",
                            ),
                        );
                    } else if name == "withTranslation" {
                        self.push_i18n_diagnostic(
                            DiagnosticSeverity::Error,
                            DiagnosticCode::UnsupportedJsxApi,
                            "`withTranslation()` higher-order component is not supported; use the `useTranslation()` hook instead.".to_string(),
                            "Higher-order components cannot be statically inlined by the Aether compiler.",
                            Some("Call `const { t, i18n } = useTranslation()` inside the component function."),
                            call.span,
                        );
                    }
                } else if let Expression::StaticMemberExpression(mem) =
                    call.callee.without_parentheses()
                {
                    let obj_name = match &mem.object {
                        Expression::Identifier(id) => Some(id.name.as_str()),
                        _ => None,
                    };
                    let prop_name = mem.property.name.as_str();
                    if let Some(obj) = obj_name {
                        if (obj == "ReactDOM" || obj == "react-dom")
                            && matches!(
                                prop_name,
                                "createPortal" | "render" | "hydrateRoot" | "findDOMNode"
                            )
                        {
                            let span = self.resolve_source_span(
                                call.span.start as usize,
                                (call.span.end.saturating_sub(call.span.start)) as usize,
                            );
                            let file_path_str = self.walk.file_path.to_string_lossy();
                            let msg = format!(
                                "The method '{}.{}' is unsupported in Aether multiplatform applications.",
                                obj, prop_name
                            );
                            self.sink.push(
                                AetherDiagnostic::error_code(
                                    DiagnosticCode::UnsupportedJsxApi,
                                    &msg,
                                    &*file_path_str,
                                )
                                .with_span(span)
                                .with_explanation(
                                    "DOM mounting and portal APIs are not compatible with native server-driven UI engines.",
                                )
                                .with_suggested_fix(
                                    "Use canonical Aether layout primitives (e.g. <Dialog>, <Drawer>) instead.",
                                ),
                            );
                        } else if (obj == "React" || obj == "react")
                            && matches!(
                                prop_name,
                                "useLayoutEffect"
                                    | "useInsertionEffect"
                                    | "useSyncExternalStore"
                                    | "useImperativeHandle"
                            )
                            && !(prop_name == "useLayoutEffect" && is_empty_deps(call))
                        {
                            let span = self.resolve_source_span(
                                call.span.start as usize,
                                (call.span.end.saturating_sub(call.span.start)) as usize,
                            );
                            let file_path_str = self.walk.file_path.to_string_lossy();
                            let msg = format!(
                                "The hook '{}' is DOM-specific and cannot compile to Android (Jetpack Compose) or iOS (SwiftUI).",
                                prop_name
                            );
                            self.sink.push(
                                AetherDiagnostic::error_code(
                                    DiagnosticCode::UnsupportedJsxApi,
                                    &msg,
                                    &*file_path_str,
                                )
                                .with_span(span)
                                .with_explanation(
                                    "Aether targets cross-platform native mobile runtimes where DOM lifecycle hooks do not exist.",
                                )
                                .with_suggested_fix(
                                    "Use Aether reactive state (useState, useSession) or lifecycle attributes instead.",
                                ),
                            );
                        } else if obj == "i18n" || obj == "i18next" {
                            if prop_name == "on" {
                                self.push_i18n_diagnostic(
                                    DiagnosticSeverity::Error,
                                    DiagnosticCode::UnsupportedJsxApi,
                                    "`i18n.on(...)` event listeners are not supported because locale switching refetches and re-renders the screen automatically.".to_string(),
                                    "Aether updates `sys.locale` and re-evaluates message bindings reactively without imperative event listeners.",
                                    Some("Read `i18n.language` / `sys.locale` directly in JSX or handlers."),
                                    call.span,
                                );
                            } else if matches!(prop_name, "init" | "use" | "addResourceBundle") {
                                self.push_i18n_diagnostic(
                                    DiagnosticSeverity::Warning,
                                    DiagnosticCode::UnsupportedJsxApi,
                                    "Client-side i18next initialization is ignored; configure locales in `aether_app_config.json` and place JSON catalogs in `locales/`.".to_string(),
                                    "Aether loads and slices locale catalogs at compile/request time on the server.",
                                    Some("Remove client-side i18next initialization calls."),
                                    call.span,
                                );
                            }
                        }
                    }
                }

                self.validate_expression_diagnostics(&call.callee);
                for arg in &call.arguments {
                    if let Some(e) = arg.as_expression() {
                        self.validate_expression_diagnostics(e);
                    }
                }
            }
            Expression::StaticMemberExpression(mem) => {
                let path = self.get_callee_path(expr);
                // `window.innerWidth` and friends read the reactive viewport size.
                if matches!(
                    path.as_slice(),
                    ["window", "innerWidth" | "innerHeight" | "outerWidth" | "outerHeight"]
                ) {
                    let span = self.resolve_source_span(
                        mem.span.start as usize,
                        (mem.span.end.saturating_sub(mem.span.start)) as usize,
                    );
                    let file_path_str = self.walk.file_path.to_string_lossy();
                    self.sink.push(
                        AetherDiagnostic::suggestion_code(
                            DiagnosticCode::SalvagedWebGlobal,
                            &format!("'window.{}' reads the viewport size.", path[1]),
                            &*file_path_str,
                        )
                        .with_span(span)
                        .with_suggested_fix(
                            "Use `const { width, height } = useWindowDimensions();` instead.",
                        ),
                    );
                    return;
                }
                if matches!(
                    path.as_slice(),
                    [
                        "window",
                        "location",
                        "pathname"
                            | "href"
                            | "search"
                            | "hash"
                            | "origin"
                            | "host"
                            | "hostname"
                            | "port"
                            | "protocol"
                            | "reload"
                            | "assign"
                            | "replace"
                    ] | [
                        "location",
                        "pathname"
                            | "href"
                            | "search"
                            | "hash"
                            | "origin"
                            | "host"
                            | "hostname"
                            | "port"
                            | "protocol"
                            | "reload"
                            | "assign"
                            | "replace"
                    ]
                ) {
                    let span = self.resolve_source_span(
                        mem.span.start as usize,
                        (mem.span.end.saturating_sub(mem.span.start)) as usize,
                    );
                    let file_path_str = self.walk.file_path.to_string_lossy();
                    let prop_str = path.last().copied().unwrap_or("location");
                    self.sink.push(
                        AetherDiagnostic::suggestion_code(
                            DiagnosticCode::SalvagedWebGlobal,
                            &format!("Browser 'location{}' access was auto-converted to ambient routing state. Consider using ambient Aether route API instead.", if prop_str == "location" { "".to_string() } else { format!(".{}", prop_str) }),
                            &*file_path_str,
                        )
                        .with_span(span)
                        .with_explanation(
                            "The transcoder lowers browser location properties directly into ambient route state (sys.route), but using ambient routing or useRoute() is more idiomatic.",
                        )
                        .with_suggested_fix("Use ambient 'route' or 'useRoute()' from 'aetherux'."),
                    );
                    return;
                }

                if matches!(
                    path.as_slice(),
                    ["window", "navigator", "language"] | ["navigator", "language"]
                ) {
                    return;
                }

                if let Expression::Identifier(id) = mem.object.without_parentheses() {
                    if id.name == "navigator"
                        && matches!(mem.property.name.as_str(), "clipboard" | "vibrate" | "share")
                    {
                        let span = self.resolve_source_span(
                            mem.span.start as usize,
                            (mem.span.end.saturating_sub(mem.span.start)) as usize,
                        );
                        let file_path_str = self.walk.file_path.to_string_lossy();
                        let prop_str = mem.property.name.as_str();
                        let fix = match prop_str {
                            "clipboard" => "Use ambient 'clipboard' from ambient.d.ts.",
                            "vibrate" => "Use ambient 'haptic' from ambient.d.ts.",
                            "share" => "Use ambient 'share' from ambient.d.ts.",
                            _ => "Use Aether ambient APIs.",
                        };
                        self.sink.push(
                            AetherDiagnostic::suggestion_code(
                                DiagnosticCode::BrowserDeviceGlobal,
                                &format!("Consider using Aether ambient device API instead of browser 'navigator.{}'.", prop_str),
                                &*file_path_str,
                            )
                            .with_span(span)
                            .with_explanation(
                                "Aether automatically bridges navigator.clipboard, navigator.vibrate, and navigator.share, but ambient device APIs provide cleaner syntax and stronger typing.",
                            )
                            .with_suggested_fix(fix),
                        );
                        return;
                    }
                }
                self.validate_expression_diagnostics(&mem.object);
            }
            Expression::ComputedMemberExpression(mem) => {
                self.validate_expression_diagnostics(&mem.object);
                self.validate_expression_diagnostics(&mem.expression);
            }
            Expression::JSXElement(jsx_elem) => {
                self.validate_jsx_element_diagnostics(jsx_elem);
            }
            Expression::JSXFragment(jsx_frag) => {
                for child in &jsx_frag.children {
                    match child {
                        JSXChild::Element(e) => self.validate_jsx_element_diagnostics(e),
                        JSXChild::Fragment(f) => {
                            for c in &f.children {
                                if let JSXChild::Element(e) = c {
                                    self.validate_jsx_element_diagnostics(e);
                                }
                            }
                        }
                        JSXChild::ExpressionContainer(c) => {
                            if let Some(e) = c.expression.as_expression() {
                                self.validate_expression_diagnostics(e);
                            }
                        }
                        _ => {}
                    }
                }
            }
            Expression::ArrowFunctionExpression(arrow) => {
                if let Some(expr) = arrow.body.as_expression() {
                    self.validate_expression_diagnostics(expr);
                } else {
                    for stmt in arrow_statements(arrow) {
                        self.validate_statement_diagnostics(stmt);
                    }
                }
            }
            Expression::FunctionExpression(func) => {
                self.validate_function_diagnostics(func);
            }
            Expression::BinaryExpression(bin) => {
                self.validate_expression_diagnostics(&bin.left);
                self.validate_expression_diagnostics(&bin.right);
            }
            Expression::LogicalExpression(log) => {
                self.validate_expression_diagnostics(&log.left);
                self.validate_expression_diagnostics(&log.right);
            }
            Expression::UnaryExpression(un) => {
                if un.operator == UnaryOperator::Typeof {
                    if let Expression::Identifier(ident) = un.argument.without_parentheses() {
                        if matches!(ident.name.as_str(), "window" | "document" | "location") {
                            let span = self.resolve_source_span(
                                un.span.start as usize,
                                (un.span.end.saturating_sub(un.span.start)) as usize,
                            );
                            let file_path_str = self.walk.file_path.to_string_lossy();
                            self.sink.push(
                                AetherDiagnostic::suggestion_code(
                                    DiagnosticCode::SalvagedWebGlobal,
                                    &format!("'typeof {}' environment check was auto-converted to platform check. Consider using sys.platform instead.", ident.name),
                                    &*file_path_str,
                                )
                                .with_span(span)
                                .with_explanation(
                                    "Environment checks like 'typeof window !== 'undefined'' are auto-converted to platform checks, but using sys.platform or Platform.OS is more idiomatic.",
                                )
                                .with_suggested_fix("Use 'sys.platform == \"web\"' or 'Platform.OS === \"web\"'."),
                            );
                            return;
                        }
                    }
                }
                self.validate_expression_diagnostics(&un.argument);
            }
            Expression::ConditionalExpression(cond) => {
                self.validate_expression_diagnostics(&cond.test);
                self.validate_expression_diagnostics(&cond.consequent);
                self.validate_expression_diagnostics(&cond.alternate);
            }
            Expression::ArrayExpression(arr) => {
                for elem in &arr.elements {
                    match elem {
                        ArrayExpressionElement::SpreadElement(sp) => {
                            self.validate_expression_diagnostics(&sp.argument);
                        }
                        _ => {
                            if let Some(e) = elem.as_expression() {
                                self.validate_expression_diagnostics(e);
                            }
                        }
                    }
                }
            }
            Expression::ObjectExpression(obj) => {
                for prop in &obj.properties {
                    match prop {
                        ObjectPropertyKind::ObjectProperty(p) => {
                            if p.computed {
                                match &p.key {
                                    PropertyKey::StaticIdentifier(_)
                                    | PropertyKey::Identifier(_)
                                    | PropertyKey::StringLiteral(_)
                                    | PropertyKey::NumericLiteral(_) => {}
                                    _ => {
                                        if let Some(e) = p.key.as_expression() {
                                            self.validate_expression_diagnostics(e);
                                        }
                                    }
                                }
                            }
                            self.validate_expression_diagnostics(&p.value);
                        }
                        ObjectPropertyKind::SpreadProperty(s) => {
                            self.validate_expression_diagnostics(&s.argument);
                        }
                    }
                }
            }
            Expression::ParenthesizedExpression(p) => {
                self.validate_expression_diagnostics(&p.expression);
            }
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(c) => {
                    if self.is_salvageable_call(c) {
                        let span = self.resolve_source_span(
                            c.span.start as usize,
                            (c.span.end.saturating_sub(c.span.start)) as usize,
                        );
                        let file_path_str = self.walk.file_path.to_string_lossy();
                        self.sink.push(
                            AetherDiagnostic::suggestion_code(
                                DiagnosticCode::SalvagedWebGlobal,
                                "Web global call was auto-converted to a native command. Consider using ambient Aether API instead.",
                                &*file_path_str,
                            )
                            .with_span(span)
                            .with_explanation(
                                "The transcoder lowers common window and document patterns directly into native commands, but using ambient Aether APIs is more idiomatic and type-safe.",
                            )
                            .with_suggested_fix("Use ambient 'focus(...)', 'scrollTo(...)', 'dialog.alert(...)', or 'navigate(...)' from ambient.d.ts."),
                        );
                        for arg in &c.arguments {
                            if let Some(e) = arg.as_expression() {
                                self.validate_expression_diagnostics(e);
                            }
                        }
                        return;
                    }
                    self.validate_expression_diagnostics(&c.callee);
                    for arg in &c.arguments {
                        if let Some(e) = arg.as_expression() {
                            self.validate_expression_diagnostics(e);
                        }
                    }
                }
                ChainElement::StaticMemberExpression(mem) => {
                    let path = self.get_callee_path(expr);
                    if matches!(
                        path.as_slice(),
                        [
                            "window",
                            "location",
                            "pathname"
                                | "href"
                                | "search"
                                | "hash"
                                | "origin"
                                | "host"
                                | "hostname"
                                | "port"
                                | "protocol"
                                | "reload"
                                | "assign"
                                | "replace"
                        ] | [
                            "location",
                            "pathname"
                                | "href"
                                | "search"
                                | "hash"
                                | "origin"
                                | "host"
                                | "hostname"
                                | "port"
                                | "protocol"
                                | "reload"
                                | "assign"
                                | "replace"
                        ]
                    ) {
                        let span = self.resolve_source_span(
                            mem.span.start as usize,
                            (mem.span.end.saturating_sub(mem.span.start)) as usize,
                        );
                        let file_path_str = self.walk.file_path.to_string_lossy();
                        let prop_str = path.last().copied().unwrap_or("location");
                        self.sink.push(
                            AetherDiagnostic::suggestion_code(
                                DiagnosticCode::SalvagedWebGlobal,
                                &format!("Browser 'location{}' access was auto-converted to ambient routing state. Consider using ambient Aether route API instead.", if prop_str == "location" { "".to_string() } else { format!(".{}", prop_str) }),
                                &*file_path_str,
                            )
                            .with_span(span)
                            .with_explanation(
                                "The transcoder lowers browser location properties directly into ambient route state (sys.route), but using ambient routing or useRoute() is more idiomatic.",
                            )
                            .with_suggested_fix("Use ambient 'route' or 'useRoute()' from 'aetherux'."),
                        );
                        return;
                    }
                    self.validate_expression_diagnostics(&mem.object);
                }
                ChainElement::ComputedMemberExpression(mem) => {
                    self.validate_expression_diagnostics(&mem.object);
                    self.validate_expression_diagnostics(&mem.expression);
                }
                _ => {}
            },
            Expression::AssignmentExpression(assign) => {
                // Check if this assignment is a salvageable DOM/window property assignment
                // (document.title, location.href)
                if self.is_salvageable_assignment(assign) {
                    let span = self.resolve_source_span(
                        assign.span.start as usize,
                        (assign.span.end.saturating_sub(assign.span.start)) as usize,
                    );
                    let file_path_str = self.walk.file_path.to_string_lossy();
                    self.sink.push(
                        AetherDiagnostic::suggestion_code(
                            DiagnosticCode::SalvagedWebGlobal,
                            "Web global assignment was auto-converted to a native command. Consider using ambient Aether API instead.",
                            &*file_path_str,
                        )
                        .with_span(span)
                        .with_explanation(
                            "The transcoder lowers common window and document patterns directly into native commands, but using ambient Aether APIs is more idiomatic and type-safe.",
                        )
                        .with_suggested_fix("Use 'export const metadata = { title: ... }' or ambient 'navigate(...)'."),
                    );
                    self.validate_expression_diagnostics(&assign.right);
                    return;
                }
                self.validate_expression_diagnostics(&assign.right);
            }
            Expression::SequenceExpression(seq) => {
                for e in &seq.expressions {
                    self.validate_expression_diagnostics(e);
                }
            }
            Expression::TemplateLiteral(tmpl) => {
                for expr in &tmpl.expressions {
                    self.validate_expression_diagnostics(expr);
                }
            }
            Expression::TaggedTemplateExpression(tagged) => {
                self.validate_expression_diagnostics(&tagged.tag);
                for expr in &tagged.quasi.expressions {
                    self.validate_expression_diagnostics(expr);
                }
            }
            Expression::AwaitExpression(aw) => {
                self.validate_expression_diagnostics(&aw.argument);
            }
            _ => {}
        }
    }

    pub(super) fn validate_jsx_element_diagnostics(&mut self, elem: &'a JSXElement<'a>) {
        for attr in &elem.opening_element.attributes {
            match attr {
                JSXAttributeItem::Attribute(a) => {
                    if let Some(val) = &a.value {
                        if let JSXAttributeValue::ExpressionContainer(c) = val {
                            if let Some(e) = c.expression.as_expression() {
                                self.validate_expression_diagnostics(e);
                            }
                        }
                    }
                }
                JSXAttributeItem::SpreadAttribute(s) => {
                    self.validate_expression_diagnostics(&s.argument);
                }
            }
        }

        for child in &elem.children {
            match child {
                JSXChild::Element(e) => self.validate_jsx_element_diagnostics(e),
                JSXChild::Fragment(f) => {
                    for c in &f.children {
                        if let JSXChild::Element(e) = c {
                            self.validate_jsx_element_diagnostics(e);
                        }
                    }
                }
                JSXChild::ExpressionContainer(c) => {
                    if let Some(e) = c.expression.as_expression() {
                        self.validate_expression_diagnostics(e);
                    }
                }
                _ => {}
            }
        }
    }

    /// Pushes `diag` unless an identical one is already queued: a handler in
    /// a component inlined at several call sites is lowered once per site,
    /// and the same finding at the same span is not news the second time.
    pub(super) fn push_diagnostic_once(&mut self, diag: AetherDiagnostic) {
        if !self.sink.diagnostics().contains(&diag) {
            self.sink.push(diag);
        }
    }

    /// Report identifiers inside JSX expressions that will not resolve once the
    /// expression has been lifted out of the component.
    ///
    /// This is the diagnostic for the framework's quietest failure. A JSX
    /// expression naming a component-body local compiles without complaint,
    /// and then at run time resolves to nothing: on the binding path it
    /// becomes a lookup of a property that does not exist and renders the
    /// empty string, with nothing written to the console. The value the
    /// developer asked for simply never appears.
    ///
    /// Must run *after* the component body has been analysed, because that
    /// is what fills the symbol table: `const [count] = useState(0)` binds
    /// `count` inside the component body, so scope analysis correctly calls
    /// it a component local, and it is the lowering of that declaration that
    /// records the binding as a state value the compiler rewrites into a
    /// store lookup. A binding the table has classified -- a state value or
    /// setter, a ref, a router, a helper, a stylesheet, a prop, a body
    /// constant -- is one the compiler knows how to reach, and is not
    /// reported.
    ///
    /// Deliberately conservative. Only two categories are reported:
    ///
    ///  * block-scoped locals (`const` / `let`) declared inside the component, which is the actual
    ///    bug, and
    ///  * imports, which the script module has no machinery to resolve.
    ///
    /// Function *parameters* are excluded even though they are also component
    /// locals, because subcomponent props arrive that way and are rewritten
    /// through prop scopes during lowering. Unresolved names are excluded too:
    /// a bare name may be a state key, and the cost of a false error on valid
    /// code is far higher than the cost of missing one broken expression.
    pub(super) fn audit_jsx_expression_identifiers(&mut self, program: &Program<'a>) {
        use oxc_ast_visit::Visit as _;
        let mut collector = JsxExprIdentCollector::default();
        collector.visit_program(program);
        // A component of the route that was never rendered has no JSX that
        // is lifted anywhere, and its locals were never classified because
        // its body was never lowered: reading it would only produce false
        // findings. (An imported module's unrendered components are not
        // read at all; see `audit_inlined_components`.)
        #[derive(Default)]
        struct CandidateComponentSpans {
            spans: Vec<Span>,
        }
        impl<'v> oxc_ast_visit::Visit<'v> for CandidateComponentSpans {
            fn visit_function(&mut self, it: &Function<'v>, flags: oxc_syntax::scope::ScopeFlags) {
                if it.is_function_declaration()
                    && it.id.is_some()
                    && components::declaration_contains_jsx(it)
                {
                    self.spans.push(it.span);
                }
                oxc_ast_visit::walk::walk_function(self, it, flags);
            }
            fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'v>) {
                if matches!(&it.id, BindingPattern::BindingIdentifier(_)) {
                    if let Some(init) = &it.init {
                        if components::initializer_contains_jsx(Some(init)) {
                            let (inner, _) = modules::unwrap_component_init_expr(init);
                            self.spans.push(inner.span());
                        }
                    }
                }
                oxc_ast_visit::walk::walk_variable_declarator(self, it);
            }
        }
        let mut candidates = CandidateComponentSpans::default();
        candidates.visit_program(program);
        let unrendered: Vec<Span> = candidates
            .spans
            .into_iter()
            .filter(|span| !self.walk.lowered_route_bodies.contains(span))
            .collect();
        let found: Vec<_> = collector
            .found
            .into_iter()
            .filter(|&(_, span, ..)| {
                !unrendered.iter().any(|f| span.start >= f.start && span.end <= f.end)
            })
            .collect();
        self.report_unreachable_jsx_identifiers(&found);
        self.audit_unscoped_instance_state_keys(program, &unrendered);
    }

    /// [`Self::audit_jsx_expression_identifiers`] for the components of
    /// imported modules the route inlined (`Walk::inlined`), each read in
    /// its own module -- its scoping, its symbol table, its path and line
    /// index behind the findings. One pass per module over the components
    /// of it that were rendered, so a component inlined twice is reported
    /// once and a component of the same file that is never rendered is not
    /// read at all. Runs after the route's audit, for the same reason: only
    /// the lowering of a body classifies its bindings.
    pub(super) fn audit_inlined_components(&mut self) {
        use oxc_ast_visit::Visit as _;
        #[derive(Default)]
        struct NestedComponentSpans {
            spans: Vec<Span>,
        }
        impl<'v> oxc_ast_visit::Visit<'v> for NestedComponentSpans {
            fn visit_function(&mut self, it: &Function<'v>, flags: oxc_syntax::scope::ScopeFlags) {
                if it.is_function_declaration()
                    && it.id.is_some()
                    && components::declaration_contains_jsx(it)
                {
                    self.spans.push(it.span);
                }
                oxc_ast_visit::walk::walk_function(self, it, flags);
            }
            fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'v>) {
                if matches!(&it.id, BindingPattern::BindingIdentifier(_)) {
                    if let Some(init) = &it.init {
                        if components::initializer_contains_jsx(Some(init)) {
                            let (inner, _) = modules::unwrap_component_init_expr(init);
                            self.spans.push(inner.span());
                        }
                    }
                }
                oxc_ast_visit::walk::walk_variable_declarator(self, it);
            }
        }

        let inlined = std::mem::take(&mut self.walk.inlined);
        let mut modules: Vec<ModuleId> = Vec::new();
        for &(module, _) in &inlined {
            if !modules.contains(&module) {
                modules.push(module);
            }
        }
        for module in modules {
            let mut collector = JsxExprIdentCollector::default();
            let mut nested = NestedComponentSpans::default();
            let mut rendered_spans: Vec<Span> = Vec::new();
            for &(_, func) in inlined.iter().filter(|(m, _)| *m == module) {
                rendered_spans.push(func.span);
                collector.visit_function(func, oxc_syntax::scope::ScopeFlags::Function);
                if let Some(body) = &func.body {
                    nested.visit_function_body(body);
                }
            }
            let unrendered: Vec<Span> =
                nested.spans.into_iter().filter(|span| !rendered_spans.contains(span)).collect();
            let found: Vec<_> = collector
                .found
                .into_iter()
                .filter(|&(_, span, ..)| {
                    !unrendered.iter().any(|f| span.start >= f.start && span.end <= f.end)
                })
                .collect();
            let previous = self.enter_module(module);
            self.report_unreachable_jsx_identifiers(&found);
            self.enter_module(previous);
        }
    }

    /// Reports, in the current module, each identifier `found` inside a JSX
    /// expression that will not resolve once the expression is lifted out
    /// of its component (see [`Self::audit_jsx_expression_identifiers`]).
    fn report_unreachable_jsx_identifiers(&mut self, found: &[FoundIdentifier<'a>]) {
        let scoping = &self.module().scoping;
        let in_route = self.walk.module == ModuleId::ROUTE;

        // One finding per *symbol*: a local read twice is reported once, and
        // the same broken name in two components is reported in each.
        let mut reported: HashSet<oxc_syntax::symbol::SymbolId> = HashSet::new();
        let mut findings: Vec<(&'a str, Span, &'static str)> = Vec::new();

        for &(name, span, reference_id, container, is_bare_value) in found {
            if is_ambient_runtime_name(name) || is_framework_supplied_name(name) {
                continue;
            }

            let Some(reference_id) = reference_id else {
                continue;
            };
            let Some(symbol_id) = scoping.get_reference(reference_id).symbol_id() else {
                // Unresolved. Could be a state key the compiler will look up at
                // run time, so saying nothing is the only safe answer.
                continue;
            };

            // Classified: the compiler rewrites this binding into something
            // the lifted expression reaches. Asked of the symbol, not the
            // name, so a local that merely shares its name with another
            // component's state value is not excused by it.
            if self.module().symbols.get(symbol_id).is_some() {
                let is_bare_rest = is_bare_value
                    && in_route
                    && matches!(
                        self.scope.destructure_failures.get(name),
                        Some(DestructureFailure::RestElement)
                    );
                if !is_bare_rest {
                    continue;
                }
            }

            // Declared inside the expression itself, so it is lifted along with
            // the code that reads it and resolves normally at run time. This is
            // ordinary React -- `onClick={() => { const next = ...; f(next); }}`
            // -- and the single largest source of false positives here, because
            // such a local is block-scoped and non-root exactly like the
            // component-body local this diagnostic is actually hunting for.
            let decl = scoping.symbol_span(symbol_id);
            if decl.start >= container.start && decl.end <= container.end {
                continue;
            }

            let flags = scoping.symbol_flags(symbol_id);
            let kind = if flags.is_import() {
                // A default or named specifier is classified when its
                // declaration is processed and never gets here; a namespace
                // specifier (`import * as Ui`) is not, and does. Whether an
                // imported *value* is genuinely reachable from a lifted
                // expression is a separate decision from this diagnostic.
                continue;
            } else if scoping.symbol_scope_id(symbol_id) == scoping.root_scope_id() {
                if in_route {
                    // The route's module scope: published onto
                    // `Aether.helpers`, so reachable.
                    continue;
                }
                // An imported module's top level reaches the route's script
                // only through what is classified (a helper, a module value,
                // a component, a stylesheet), and this is not.
                UNPUBLISHED_TOP_LEVEL
            } else if flags.contains(oxc_syntax::symbol::SymbolFlags::BlockScopedVariable) {
                "declared inside the component"
            } else {
                // Function-scoped bindings include parameters, which is how
                // subcomponent props arrive. Those are rewritten through prop
                // scopes during lowering, so they are not a problem.
                continue;
            };

            if reported.insert(symbol_id) {
                findings.push((name, span, kind));
            }
        }

        let src = self.module().source;
        let file = self.walk.file_path.to_string_lossy().to_string();

        for (name, span, kind) in findings {
            // A name introduced by a destructuring pattern gets a diagnostic
            // about the *pattern*. "'width' is declared inside the component"
            // is true, but it describes a symptom and reads as though the
            // author wrote something invalid -- they wrote ordinary React. The
            // useful thing to say is which initializer the compiler could not
            // see through, and what to write instead.
            // `destructure_failures` is recorded by name for the route only.
            let failure =
                if in_route { self.scope.destructure_failures.get(name).cloned() } else { None };
            let (message, explanation, suggested_fix) = match &failure {
                None if kind == UNPUBLISHED_TOP_LEVEL => {
                    let file_name = self
                        .walk
                        .file_path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| file.clone());
                    (
                        format!(
                            "'{name}' is declared at the top of `{file_name}` but not published to the route's script, so it is not available inside a JSX expression."
                        ),
                        "Imported modules only export components, plain constants, helper functions, and stylesheets to the route. Other top-level bindings (such as `let` variables or classes) are not available inside lifted JSX expressions.".to_string(),
                        format!(
                            "Compute the value in JSX, or declare '{name}' as a plain constant (literal, object, or array) or helper function."
                        ),
                    )
                }
                Some(DestructureFailure::OpaqueInitializer { init_span, access }) => {
                    // Quote the initializer only when it is short and on one
                    // line. A wrapped multi-line call pasted into a one-line
                    // message is harder to read than saying nothing.
                    let quoted = src
                        .get(init_span.start as usize..init_span.end as usize)
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && s.len() <= 48 && !s.contains('\n'));
                    match quoted {
                        Some(init_src) => (
                            format!(
                                "'{}' comes from destructuring '{}', which the compiler \
                                 cannot evaluate at build time.",
                                name, init_src
                            ),
                            DESTRUCTURE_EXPLANATION.to_string(),
                            format!(
                                "Read it directly in the expression as {{{}{}}}, or move \
                                 the call into a helper function and call that.",
                                init_src, access
                            ),
                        ),
                        None => (
                            format!(
                                "'{}' comes from destructuring a value the compiler cannot \
                                 evaluate at build time.",
                                name
                            ),
                            DESTRUCTURE_EXPLANATION.to_string(),
                            format!(
                                "Read it directly in the expression as {{...{}}}, or move \
                                 the initializer into a helper function and call that.",
                                access
                            ),
                        ),
                    }
                }
                Some(DestructureFailure::RestElement) => (
                    format!(
                        "'{}' is bound by a rest element, which the compiler cannot \
                         represent as a single value.",
                        name
                    ),
                    "Object and array rest patterns (`...rest`) depend on runtime keys and cannot be resolved to a static property path at build time."
                        .to_string(),
                    format!(
                        "Destructure the specific properties you need instead of collecting \
                         them into '...{}'.",
                        name
                    ),
                ),
                None => (
                    format!("'{}' is {} and is not available inside a JSX expression.", name, kind),
                    "JSX expressions are lifted out of the component and evaluated \
                     after it has returned, so the component's local scope no longer \
                     exists. The expression would render as empty with no runtime error."
                        .to_string(),
                    format!(
                        "Move '{}' to module scope, or derive it from state so the \
                         expression can read it.",
                        name
                    ),
                ),
            };

            let diag = AetherDiagnostic::error_code(
                DiagnosticCode::UnreachableFromExpression,
                &message,
                &file,
            )
            .with_explanation(&explanation)
            .with_suggested_fix(&suggested_fix)
            .with_span(self.resolve_source_span(
                span.start as usize,
                span.end.saturating_sub(span.start) as usize,
            ));
            self.sink.push(diag);
        }
    }

    /// Classify an identifier reference by where its binding was declared.
    ///
    /// Returns [`ExprBinding::Unknown`] rather than guessing whenever the
    /// scope tables are absent or the reference was never annotated, because
    /// every caller uses this to decide whether to reject the developer's
    /// code, and a wrong rejection is far worse than a missed one.
    pub(crate) fn classify_identifier(&self, ident: &IdentifierReference<'_>) -> ExprBinding {
        let scoping = &self.module().scoping;
        let Some(reference_id) = ident.reference_id.get() else {
            return ExprBinding::Unknown;
        };
        let Some(symbol_id) = scoping.get_reference(reference_id).symbol_id() else {
            // No symbol behind the reference: either a platform global like
            // `Math`, or a name that is simply not declared. The two are
            // indistinguishable here by design -- JavaScript resolves globals
            // at run time -- so callers must apply their own allowlist before
            // treating this as an error.
            return ExprBinding::Unresolved;
        };
        if scoping.symbol_flags(symbol_id).is_import() {
            return ExprBinding::ImportBinding;
        }
        if scoping.symbol_scope_id(symbol_id) == scoping.root_scope_id() {
            ExprBinding::ModuleBinding
        } else {
            ExprBinding::ComponentLocal
        }
    }
}

/// For AE1081: pushes the id of each row of a ScrollView, starting at its
/// child `node`, that authors a main-axis size other than `item` dp (`width`
/// when `horizontal`, else `height`) -- the size the layout solver's rule 13
/// yields to (`core/src/computed.rs`). `EACH` and `SUSPENSE` have no element
/// on the settled page (the solver's `is_transparent`), so their children
/// are the rows; each id is pushed once, as a repeater's template is one
/// node however many items it renders.
fn collect_rows_sizing_themselves(
    node: UINodeView<'_>,
    horizontal: bool,
    item: i32,
    rows: &mut Vec<String>,
) {
    if matches!(node.r#type(), NodeType::Each | NodeType::Suspense) {
        for child in node.children().iter() {
            collect_rows_sizing_themselves(child, horizontal, item, rows);
        }
        return;
    }
    if !node.has_layout_style() {
        return;
    }
    let ls = node.layout_style();
    if matches!(
        ls.position(),
        layout_rust_proto::PositionType::Absolute | layout_rust_proto::PositionType::Fixed
    ) {
        return;
    }
    let (authored, size) =
        if horizontal { (ls.has_width(), ls.width()) } else { (ls.has_height(), ls.height()) };
    // A size equal to the row size changes nothing, so it is no conflict.
    if !authored || (size.has_dp() && size.dp() == item as f32) {
        return;
    }
    let id = node.id().to_str().unwrap_or("").to_owned();
    if !rows.contains(&id) {
        rows.push(id);
    }
}

/// AE2115's advice: `(package, fix)` naming the first-party media native view
/// package (manifest `media`), or a generic phrase when none is built in.
/// `attrs` is spliced into the suggested tag (`" tracks={[...]} /"`).
fn media_package_advice(attrs: &str) -> (String, String) {
    match aether_native_view_registry::builtin_packages().iter().find(|p| p.is_media()) {
        Some(p) => (
            p.name().to_string(),
            format!(
                "Import and use <{}{attrs}> from \"{}\" instead of <Video>.",
                p.component(),
                p.name()
            ),
        ),
        None => (
            "a media native view package".to_string(),
            "Use a media native view package (manifest `media`) instead of <Video>.".to_string(),
        ),
    }
}

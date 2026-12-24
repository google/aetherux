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

// src/lib.rs
// High-Performance Pure Protobuf (UPB) Egress Transcoder Core Library for AetherUX

// This crate renders markup from compiler output and must never need raw
// pointers to do it. Kept enforceable rather than aspirational: the only
// `unsafe` it ever had was a `from_utf8_unchecked` in `base62`, removed in
// favour of the checked call.
#![forbid(unsafe_code)]

pub mod atomic;
pub mod base62;
pub mod constants;
pub mod csp;
pub mod css;
pub mod diagnostic;
pub mod dictionary;
pub mod expr;
pub(crate) mod html;
pub mod image_metadata;
pub mod js;
pub mod lazy_scroll;
pub mod manifest_lift;
pub mod native_views;
pub mod route;
pub mod url_base;
pub mod web;

pub use constants::*;
pub use diagnostic::*;
pub use dictionary::*;
pub use html::icon::WebIconBundle;
pub use image_metadata::*;
pub use route::*;

pub use ::aether_build_version;

use aether_style_kv::CssKeyword;
use std::borrow::Cow;

/// Rewrites `buf[from..]` from `<span>TEXT</span>` to `TEXT` when that is all
/// it holds: the wrapper a static text child renders as when it has no
/// attribute -- no id, class, style, ARIA or binding marker -- so that nothing
/// on the page can address it, and `TEXT` holds no markup (no `<`: a text
/// binding's `<!--ae-s:...-->` markers, which the runtime finds by their
/// position, keep their span). For a `<button>`'s label, which the browser
/// lays out the same either way. Returns whether it rewrote.
pub fn unwrap_bare_span(buf: &mut String, from: usize) -> bool {
    let Some(tail) = buf.get(from..) else { return false };
    let Some(inner) = tail.strip_prefix("<span>").and_then(|t| t.strip_suffix("</span>")) else {
        return false;
    };
    if inner.is_empty() || inner.contains('<') {
        return false;
    }
    let inner = inner.to_string();
    buf.truncate(from);
    buf.push_str(&inner);
    true
}

pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    escape_html_into(&mut out, s);
    out
}

/// [`escape_html`] appended to an existing buffer, so a sink that is already
/// building a string does not pay for an intermediate one. Text with nothing
/// to escape, which is nearly all of it, is copied in one `push_str`.
pub fn escape_html_into(out: &mut String, s: &str) {
    if !s.bytes().any(|b| matches!(b, b'&' | b'<' | b'>' | b'"' | b'\'')) {
        out.push_str(s);
        return;
    }
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
}

/// What the renderer writes in place of a URL it refuses (see [`safe_url`]).
/// Resolves to nothing in every browser; the fragment names the sanitizer so
/// the substitution is recognisable in a rendered page.
pub const URL_INVALID: &str = "about:invalid#zAetherz";

/// Whether `url` may be written into an attribute the browser navigates to
/// or loads from (`href`, `src`, `action`, `formaction`, `ae-to`, ...).
///
/// The policy is Closure's `SafeUrl.sanitize`: a URL is accepted if it is
/// relative -- nothing that reads as a scheme before the first `/`, `?` or
/// `#` -- or if it starts with `http:`, `https:`, `mailto:` or `tel:`, case
/// insensitively. Everything else is refused: `javascript:`, `vbscript:`,
/// `data:`, `blob:`, unknown schemes. The relative test is what makes the
/// check robust: a colon anywhere in the leading segment refuses the URL, so
/// `java\tscript:` or `JAVASCRIPT:` (which browsers accept as `javascript:`)
/// never reaches the allow-list branch. A leading segment containing `&` is
/// refused too, so an entity-encoded colon cannot smuggle a scheme through a
/// sink that decodes entities.
pub fn is_safe_url(url: &str) -> bool {
    let head_end = url.find(|c| matches!(c, '/' | '?' | '#')).unwrap_or(url.len());
    let head = &url[..head_end];
    if !head.contains(':') && !head.contains('&') {
        return true;
    }
    ["http:", "https:", "mailto:", "tel:"].iter().any(|scheme| has_scheme(url, scheme))
}

fn has_scheme(url: &str, scheme: &str) -> bool {
    url.len() >= scheme.len()
        && url.as_bytes()[..scheme.len()].eq_ignore_ascii_case(scheme.as_bytes())
}

/// `url` if [`is_safe_url`] accepts it, otherwise [`URL_INVALID`]. The result
/// still has to be attribute-escaped by the caller; this decides only what the
/// browser would do with the value once it has read it.
pub fn safe_url(url: &str) -> Cow<'_, str> {
    if is_safe_url(url) {
        Cow::Borrowed(url)
    } else {
        Cow::Borrowed(URL_INVALID)
    }
}

fn rewrite_host_image_url(url: &str) -> Option<String> {
    let url = url.trim();
    for (scheme, dir) in [("client_resource://", "client_resource")] {
        if has_scheme(url, scheme) {
            let name = url[scheme.len()..].trim();
            if !name.is_empty()
                && !name.starts_with('/')
                && !name.ends_with('/')
                && !name.contains("..")
                && !name.contains("//")
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/'))
            {
                return Some(format!("/_aether/assets/{dir}/{name}.svg"));
            }
            return None;
        }
    }
    None
}

/// [`safe_url`] for an image source, which additionally accepts `data:image/`
/// URLs (inline LQIP placeholders) and rewrites the host image scheme
/// `client_resource://` to a static asset path
/// (`/_aether/assets/client_resource/<name>.svg`).
pub fn safe_image_url(url: &str) -> Cow<'_, str> {
    if let Some(asset_url) = rewrite_host_image_url(url) {
        return Cow::Owned(asset_url);
    }
    if has_scheme(url, "data:image/") || is_safe_url(url) {
        Cow::Borrowed(url)
    } else {
        Cow::Borrowed(URL_INVALID)
    }
}

/// Text that may be written inside an HTML comment (`<!-- ... -->`).
///
/// Nothing is decoded inside a comment, so escaping does not apply; what ends
/// a comment early is the sequence `-->` (or `--!>`, or a nested `<!-->`), and
/// every one of them contains two adjacent hyphens. The renderer's comment
/// payloads always follow a fixed `ae-...:` prefix, so the comment-start
/// forms (`<!-->`, `<!--->`) cannot arise either. Rewriting the second of any
/// two adjacent hyphens to `_` therefore guarantees the comment closes exactly
/// where the renderer closes it, and leaves every identifier, dotted state key
/// and hash -- none of which contain `--` -- byte-for-byte unchanged, which
/// matters because the runtime matches slot comments on that text.
pub fn comment_safe(s: &str) -> Cow<'_, str> {
    if !s.contains("--") {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut prev_hyphen = false;
    for c in s.chars() {
        if c == '-' && prev_hyphen {
            out.push('_');
            prev_hyphen = false;
        } else {
            out.push(c);
            prev_hyphen = c == '-';
        }
    }
    Cow::Owned(out)
}

/// Whether `name` may be written as an attribute *name*.
///
/// Attribute values are escaped, but a name is syntax: `x" onmouseover="...`
/// as a name puts a handler on the element however carefully the value is
/// quoted. Names are therefore restricted to ASCII letters, digits, `_`, `-`,
/// `.` and `:` (which admits `data-*`, `aria-*`, `ae-*`, `xlink:href` and
/// every SVG presentation attribute), and event-handler names (`on*`, in any
/// case) are refused outright: nothing the renderer emits is ever meant to be
/// one, and a layout that names one is asking for inline script.
pub fn is_safe_attr_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':')) {
        return false;
    }
    !name.as_bytes()[..2.min(name.len())].eq_ignore_ascii_case(b"on")
}

/// Whether `name` may be written as a CSS property name inside a `style`
/// attribute: an identifier, optionally with the `--` custom-property prefix
/// or a vendor `-` prefix. Anything else (`color: red; x`, `}`, `<`) is a
/// declaration boundary or markup pretending to be a name.
pub fn is_safe_css_property_name(name: &str) -> bool {
    let body = name.strip_prefix("--").or_else(|| name.strip_prefix('-')).unwrap_or(name);
    let mut chars = body.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
}

pub use base62::*;
pub use css::{
    classify_unsupported_selector, compile_global_styles, create_builtin_animation_config,
    extract_keyframes_from_css, format_css_passthrough, generate_suggestion_hint,
    get_builtin_animation_tracks, map_allowed_tag_selector, parse_animation_shorthand,
    parse_css_from_cleaned_ordered_with_spans, parse_css_to_layer_with_profile,
    parse_css_to_layer_with_sink, parse_keyframes_block, parse_selector_target,
    tokenize_css_value_respecting_parens, write_style_assets_to_disk, AppStylesConfig, AtomicRule,
    AtomicStyleRegistry, CompilationMode, CssPassthroughRule, FrameworkScriptsConfig,
    FrameworkStylesConfig, FrozenAtomicRegistry, ParsedCssSelectorSpan, ScriptInlineStrategy,
    StyleInlineStrategy, TranscodedCssResult, TranscodedGlobalStylesResult,
};
pub use expr::{
    encode_uri_component, evaluate_proto_expr_value, find_proto_input_binding_key,
    is_proto_ast_expression, proto_ast_to_expr_string, proto_ast_to_js_body,
};
// The crate's one public path for the transcoder: `aether_web_ssr::X`. `html` and its
// submodules are private, so their layout can change without touching callers.
pub use html::actions::extract_action_string;
pub use html::entry::{
    extract_upb_screen_initial_state_json, extract_upb_screen_initial_state_value,
    transcode_protobuf_direct_single_pass, transcode_protobuf_direct_single_pass_with_options,
    transcode_protobuf_direct_single_pass_with_parsed_state,
    transcode_protobuf_direct_single_pass_with_trust, transcode_protobuf_single_pass,
    transcode_tree_patches, transcode_tree_patches_bytes, transcode_upb_screen_direct,
    transcode_upb_screen_direct_with_options, transcode_upb_screen_direct_with_parsed_state,
    transcode_upb_screen_direct_with_trust, transcode_upb_screen_view_direct_with_prepass,
    tree_patch_script_route, WebDomPatch, WebTreePatchBundle,
};
pub use html::prepass::{compute_upb_screen_node_metrics, ScreenPrepassMeta};
pub use html::proto_util::{
    literal_value_to_string, parse_upb_screen_from_bytes, with_zero_copy_screen_view,
};
pub use html::route_scripts::{
    route_script_stem, route_script_url, RouteScripts, ROUTE_SCRIPTS_URL_PREFIX,
};
pub use html::tags::{is_block_layout_tag, is_plain_block_div};
pub use lazy_scroll::{is_crawler_or_no_js_request, SsrRenderOptions};
pub use web::{
    escape_inline_style, format_cache_status, format_cache_status_str, format_media_query_script,
    format_server_timing, format_styles_url, CanonicalLayoutArtifacts, FragmentTiming,
    RepeaterSlot, SlotFragment, WebHeadConfig,
};

pub extern crate layout_rust_proto;
pub use layout_rust_proto::{
    A11YLiveMode, A11YLiveMode as A11yLiveMode, Action, AnimatedPropertyType, AnimationConfig,
    AnimationDirection, AnimationRepeatMode, AnimationTrack, BorderSide, ColorValue,
    ColorValueView, Command, CommandType, DelayedCommandParams, DesignToken, DesignTokenView,
    DesignTokens, DesignTokensView, DimensionValue, DimensionValueView, EntitySet,
    FetchResourceParams, InvalidateResourcesParams, KeyframeStop, Layer, LayoutDirection,
    LayoutResponse, LayoutStyle, LayoutStyleView, NavigateParams, NodeType, ParallelCommandParams,
    PatchOpType, ServerActionParams, SetStateParams, StateBinding, StateDelta, StatePatchOperation,
    StyleClass, StyleLayer, StyleSheet, SyncTriggerType, TextDecoration, TextStyle, TextStyleView,
    TextTransform, ToggleStateParams, UINode, UINodeView, UIScreen, UIScreenView,
};

pub type ProtoUINode = layout_rust_proto::UINode;
pub type ProtoUIScreen = layout_rust_proto::UIScreen;

pub extern crate expr_rust_proto;
pub use expr_rust_proto::{
    constant::ConstantKindOneof,
    expr::{
        create_struct::Entry as ProtoStructEntry, Call as ProtoCall, CallView as ProtoCallView,
        Comprehension as ProtoComprehension, ComprehensionView as ProtoComprehensionView,
        CreateList as ProtoList, CreateListView as ProtoListView, CreateStruct as ProtoStruct,
        ExprKindOneof, Ident as ProtoIdent, IdentView as ProtoIdentView, Select as ProtoSelect,
        SelectView as ProtoSelectView,
    },
    Constant as ProtoConstant, ConstantView as ProtoConstantView, Expr as ProtoExpr,
    ExprView as ProtoExprView,
};

pub extern crate repository_bundle_rust_proto;
pub use ::protobuf::Parse as ProtoParse;
pub use ::protobuf::Serialize as ProtoSerialize;
pub use repository_bundle_rust_proto::{
    ProtoLayoutTemplate, ProtoLayoutTemplateView, ProtoRepositoryBundle, ProtoRepositoryBundleView,
    ProtoStylesheet, ProtoStylesheetView, ProtoWebLayoutTemplate, ProtoWebLayoutTemplateView,
    ProtoWebRepeaterSlot, ProtoWebRepeaterSlotView, ProtoWebRowPart, ProtoWebRowPartView,
    ProtoWebRowRead, ProtoWebRowReadView, ProtoWebRowTemplate, ProtoWebRowTemplateView,
    ProtoWebSlotFragment, ProtoWebSlotFragmentView, ProtoWebStateSlot, ProtoWebStateSlotView,
};

pub fn format_title_from_slug(slug: &str) -> String {
    slug.split(&['-', '_', '/'][..])
        .filter(|s| !s.is_empty())
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                None => String::new(),
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub use aether_common::{
    fnv1a_32, fnv1a_32_hex, fnv1a_32_slices, fnv1a_64, fnv1a_64_hex, fnv1a_64_slices,
    fnv1a_hash_bytes,
};

/// A repeater's filter, flattened into the form the renderer actually needs.
///
/// This mirrors the typed `FilterInfo` rather than replacing it. The proto keeps
/// `keywords_field` separate because it is a different kind of data; by the time
/// matching happens it is just one more field, so it is folded into `fields` and
/// retained here only so a caller can still tell the two apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterSpec {
    /// State key holding the query, with any `state.`/`props.` prefix stripped.
    pub query_key: String,
    /// Every field compared against the query.
    pub fields: Vec<String>,
    pub match_mode: layout_rust_proto::MatchMode,
    /// Cap on kept items. Zero means no cap.
    pub max_results: usize,
}

impl FilterSpec {
    /// Whether one item passes the query.
    ///
    /// An empty query passes everything, which is what makes a filtered list
    /// with no query simply the whole list. Comparison is case-insensitive; the
    /// query is expected to be lowercased already.
    pub fn matches(&self, item: &serde_json::Value, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        self.fields.iter().any(|field| {
            item.get(field.as_str())
                .and_then(|v| v.as_str())
                .map(|s| {
                    let s = s.to_lowercase();
                    match self.match_mode {
                        layout_rust_proto::MatchMode::Prefix => s.starts_with(query),
                        layout_rust_proto::MatchMode::Exact => s == query,
                        // Unspecified reads as substring, the default an author
                        // who did not think about matching almost always wants.
                        _ => s.contains(query),
                    }
                })
                .unwrap_or(false)
        })
    }

    /// The match mode as it travels to the runtime.
    ///
    /// Unspecified is spelled out as `substring` rather than omitted so that the
    /// attribute always says what it means, and a reader never has to know what
    /// the default is.
    pub fn mode_str(&self) -> &'static str {
        match self.match_mode {
            layout_rust_proto::MatchMode::Prefix => "prefix",
            layout_rust_proto::MatchMode::Exact => "exact",
            _ => "substring",
        }
    }
}

// Inlined core stylesheets
const CORE_RESET_CSS: &str = include_str!(env!("AETHER_RESET_CSS_PATH"));
const AETHER_BASE_CSS: &str = include_str!(env!("AETHER_BASE_CSS_PATH"));
const AETHER_COMPONENTS_CSS: &str = include_str!(env!("AETHER_COMPONENTS_CSS_PATH"));
const AETHER_DOCS_CSS: &str = include_str!(env!("AETHER_DOCS_CSS_PATH"));
const AETHER_DOCS_THEME_CSS: &str = include_str!(env!("AETHER_DOCS_THEME_CSS_PATH"));
const AETHER_COLOR_SCHEME_JS: &str = include_str!(env!("AETHER_COLOR_SCHEME_JS_PATH"));
const AETHER_MEDIA_QUERY_JS: &str = include_str!(env!("AETHER_MEDIA_QUERY_JS_PATH"));
const AETHER_BASE_WEB_CSS: &str = include_str!(env!("AETHER_BASE_WEB_CSS_PATH"));
const AETHER_COMPONENTS_WEB_CSS: &str = include_str!(env!("AETHER_COMPONENTS_WEB_CSS_PATH"));
const AETHER_DOCS_WEB_CSS: &str = include_str!(env!("AETHER_DOCS_WEB_CSS_PATH"));
const AETHER_DOCS_THEME_WEB_CSS: &str = include_str!(env!("AETHER_DOCS_THEME_WEB_CSS_PATH"));
const AETHER_CAMERA_CSS: &str = include_str!(env!("AETHER_CAMERA_CSS_PATH"));
const AETHER_LIGHTBOX_CSS: &str = include_str!(env!("AETHER_LIGHTBOX_CSS_PATH"));
const AETHER_TOKENS_JSON: &str = include_str!(env!("AETHER_TOKENS_JSON_PATH"));

pub fn get_core_reset_css() -> &'static str {
    CORE_RESET_CSS
}

pub fn get_aether_tokens_json() -> &'static str {
    AETHER_TOKENS_JSON
}

pub fn get_aether_base_css() -> &'static str {
    AETHER_BASE_CSS
}

pub fn get_aether_components_css() -> &'static str {
    AETHER_COMPONENTS_CSS
}

/// The documentation shell's cross-platform structure (`core/styles/aether-docs.css`),
/// for an app that mounts markdown (`FrameworkStylesConfig::docs`). It compiles into the
/// components layer.
pub fn get_aether_docs_css() -> &'static str {
    AETHER_DOCS_CSS
}

/// The documentation shell's cross-platform look (`core/styles/aether-docs-theme.css`), for an
/// app that mounts markdown. It compiles into the theme layer, after the app's `theme.css`.
pub fn get_aether_docs_theme_css() -> &'static str {
    AETHER_DOCS_THEME_CSS
}

pub fn get_aether_color_scheme_js() -> &'static str {
    AETHER_COLOR_SCHEME_JS
}

pub fn get_aether_media_query_js() -> &'static str {
    AETHER_MEDIA_QUERY_JS
}

pub fn get_aether_base_web_css() -> &'static str {
    AETHER_BASE_WEB_CSS
}

pub fn get_aether_components_web_css() -> &'static str {
    AETHER_COMPONENTS_WEB_CSS
}

/// The documentation shell's web-only structure (`aether-docs.web.css`), for an app that
/// mounts markdown (`FrameworkStylesConfig::docs`). It ships in `@layer components`.
pub fn get_aether_docs_web_css() -> &'static str {
    AETHER_DOCS_WEB_CSS
}

/// The documentation shell's web-only look (`aether-docs-theme.web.css`), for an app that
/// mounts markdown. It ships in `@layer theme`, after `aether-docs-theme.css`.
pub fn get_aether_docs_theme_web_css() -> &'static str {
    AETHER_DOCS_THEME_WEB_CSS
}

pub fn get_core_camera_css() -> &'static str {
    AETHER_CAMERA_CSS
}

pub fn get_core_lightbox_css() -> &'static str {
    AETHER_LIGHTBOX_CSS
}

pub fn strip_magic_bytes(b: &[u8]) -> &[u8] {
    let magic = [0xAE, 0x0B, 0x1D, 0x1D];
    if b.len() >= 36 && b[(b.len() - 4)..] == magic {
        &b[..(b.len() - 36)]
    } else {
        b
    }
}

/// Reads the typed `LayoutStyle.align_items` value for a node.
///
/// This is the only representation of alignment. The legacy flat scalar it
/// replaced has been deleted and its field number reserved. Do not reintroduce
/// a fallback; if a value is missing here, fix the compiler that dropped it.
pub fn resolve_align_items<'a>(node: &layout_rust_proto::UINodeView<'a>) -> &'a str {
    if !node.has_layout_style() {
        return "";
    }
    node.layout_style().align_items().css()
}

/// Reads the typed `LayoutStyle.justify_content` value for a node.
///
/// This is the only representation of main-axis distribution. The legacy flat
/// scalar it replaced has been deleted and its field number reserved.
pub fn resolve_justify_content<'a>(node: &layout_rust_proto::UINodeView<'a>) -> &'a str {
    if !node.has_layout_style() {
        return "";
    }
    node.layout_style().justify_content().css()
}

/// Reads the typed `LayoutStyle.gap` for a node, in whole dp.
///
/// Only the `dp` arm round-trips; a `percentage` or `token_key` gap returns
/// `None` rather than being coerced to 0, which would silently mean "no gap".
/// This is the only representation of gap. The legacy flat scalar it replaced
/// has been deleted and its field number reserved.
pub fn resolve_gap_dp(node: &layout_rust_proto::UINodeView<'_>) -> Option<i32> {
    if !node.has_layout_style() {
        return None;
    }
    let gap = node.layout_style().gap();
    if gap.has_dp() {
        return Some(gap.dp() as i32);
    }
    None
}

/// Reads the typed `LayoutStyle.direction` value for a node.
///
/// This is the only representation of layout axis, for stacks and scroll views
/// alike. The legacy per-node booleans it replaced have been deleted and their
/// field numbers reserved. Do not reintroduce a fallback; one of those booleans
/// had no writer at all, which is why every horizontal scroll view once
/// rendered vertically on the native clients.
pub fn resolve_direction<'a>(node: &layout_rust_proto::UINodeView<'a>) -> &'a str {
    if !node.has_layout_style() {
        return "";
    }
    node.layout_style().direction().css()
}

/// Reports whether a node lays out along the horizontal axis.
///
/// Both `horizontal` and `row` are accepted because the source languages spell
/// the same axis differently.
pub fn is_horizontal_direction(node: &layout_rust_proto::UINodeView<'_>) -> bool {
    aether_style_kv::parse_direction(resolve_direction(node))
        == Some(aether_style_kv::FlexAxis::Row)
}

/// Whether `node` is a collapsing header's container (STATE_SEMANTICS.md §13): it has the config,
/// and its first child (the header) is followed by a vertical scroll view.
pub fn is_collapsing_header_container(node: &layout_rust_proto::UINodeView<'_>) -> bool {
    node.has_collapsing_header()
        && node.children().get(1).is_some_and(|s| {
            s.r#type() == layout_rust_proto::NodeType::ScrollView && !is_horizontal_direction(&s)
        })
}

/// Transcodes a JSON screen fixture into a serialized `UIScreen`: node types, text, custom types,
/// handlers, animation and gesture config, plain bindings and `component_props`.
///
/// It writes no styles. Styles reach every client only through a compiler's style lowering
/// and the linker, so a JSON attribute such as `direction` stays a plain prop.
pub fn transcode_dynamic_layout(json_str: &str) -> Vec<u8> {
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) {
        let mut screen = UIScreen::new();
        if let Some(id) = val
            .get("screenId")
            .or_else(|| val.get("screen_id"))
            .or_else(|| val.get("id"))
            .and_then(|v| v.as_str())
        {
            screen.set_screen_id(id);
        }
        if let Some(title) = val.get("title").and_then(|v| v.as_str()) {
            screen.set_title(title);
        }
        if let Some(root_val) = val.get("root") {
            let root = build_ui_node_from_json(root_val);
            screen.set_root(root);
        }
        if let Ok(bytes) = screen.serialize() {
            return bytes;
        }
    }
    Vec::new()
}

fn build_ui_node_from_json(val: &serde_json::Value) -> UINode {
    let mut node = UINode::new();
    if let Some(id) = val.get("id").and_then(|v| v.as_str()) {
        node.set_id(id);
    }
    if let Some(t) = val.get("type").and_then(|v| v.as_str()) {
        match t.to_lowercase().as_str() {
            "box" => node.set_type(NodeType::Box),
            "stack" => node.set_type(NodeType::Stack),
            "text" => node.set_type(NodeType::Text),
            "image" => node.set_type(NodeType::Image),
            "input" => node.set_type(NodeType::Input),
            "scrollview" | "scroll_view" => node.set_type(NodeType::ScrollView),
            "svg" | "canvas" => node.set_type(NodeType::Svg),
            "html" => node.set_type(NodeType::Html),
            "button" => node.set_type(NodeType::Button),
            "checkbox" => node.set_type(NodeType::Checkbox),
            "radio" | "radiobutton" | "radio_button" => node.set_type(NodeType::RadioButton),
            "slider" => node.set_type(NodeType::Slider),
            "switch" => node.set_type(NodeType::Switch),
            "picker" | "select" => node.set_type(NodeType::Picker),
            "datepicker" | "date_picker" => node.set_type(NodeType::DatePicker),
            _ => node.set_type(NodeType::Box),
        }
    }
    if let Some(ct) =
        val.get("customType").or_else(|| val.get("custom_type")).and_then(|v| v.as_str())
    {
        node.set_custom_type(ct);
    }
    if let Some(attrs) = val.get("attributes").and_then(|v| v.as_object()) {
        for (k, v) in attrs {
            if k == "value" && node.r#type() == NodeType::Text {
                if let Some(s) = v.as_str() {
                    node.set_text_value(s);
                }
            }
            if k == "custom_type" || k == "customType" {
                if let Some(s) = v.as_str() {
                    node.set_custom_type(s);
                }
            }
            if k == "scrollOnEndReached" || k == "onEndReached" {
                if let Some(s) = v.as_str() {
                    push_script_action(&mut node, TRIGGER_END_REACHED, s);
                }
            }
            if k == "scrollEndReachedThreshold" {
                if let Some(f) = v
                    .as_str()
                    .and_then(|s| s.parse::<f32>().ok())
                    .or_else(|| v.as_f64().map(|f| f as f32))
                {
                    node.set_scroll_end_reached_threshold(f);
                }
            }
            if k == "scrollIsLoadingKey" {
                if let Some(s) = v.as_str() {
                    node.set_scroll_is_loading_key(s);
                }
            }
            if k == "animationDurationMs" {
                if let Some(i) = v
                    .as_str()
                    .and_then(|s| s.parse::<i32>().ok())
                    .or_else(|| v.as_i64().map(|i| i as i32))
                {
                    node.animation_mut().set_duration_ms(i);
                }
            }
            if k == "animationCurve" {
                if let Some(s) = v.as_str() {
                    node.animation_mut().set_curve(s);
                }
            }
            if k == "gestureOnDoubleTap" || k == "onDoubleTap" {
                if let Some(s) = v.as_str() {
                    push_script_action(&mut node, TRIGGER_DOUBLE_TAP, s);
                }
            }
            if k == "gestureOnLongPress" || k == "onLongPress" {
                if let Some(s) = v.as_str() {
                    push_script_action(&mut node, TRIGGER_LONG_PRESS, s);
                }
            }
            if k == "gestureDragXKey" {
                if let Some(s) = v.as_str() {
                    node.gesture_mut().set_drag_x_key(s);
                }
            }
            if k == "gestureDragYKey" {
                if let Some(s) = v.as_str() {
                    node.gesture_mut().set_drag_y_key(s);
                }
            }
            let mut lit = layout_rust_proto::LiteralValue::new();
            if let Some(s) = v.as_str() {
                lit.set_string_value(s);
            } else if let Some(i) = v.as_i64() {
                lit.set_int_value(i);
            } else if let Some(f) = v.as_f64() {
                lit.set_double_value(f);
            } else if let Some(b) = v.as_bool() {
                lit.set_bool_value(b);
            }
            node.component_props_mut().insert(k.as_str(), lit);
        }
    }
    if let Some(bindings) =
        val.get("stateBindings").or_else(|| val.get("state_bindings")).and_then(|v| v.as_object())
    {
        for (k, v) in bindings {
            if let Some(s) = v.as_str() {
                let mut sb = layout_rust_proto::StateBinding::new();
                sb.set_key(k);
                let mut expr = expr_rust_proto::Expr::new();
                let mut ident = expr_rust_proto::expr::Ident::new();
                ident.set_name(s);
                expr.set_ident_expr(ident);
                sb.set_ast(expr);
                node.state_bindings_mut().push(sb);
            }
        }
    }
    if let Some(children) = val.get("children").and_then(|v| v.as_array()) {
        for child_val in children {
            let child_node = build_ui_node_from_json(child_val);
            node.children_mut().push(child_node);
        }
    }
    node
}

/// Appends a script-only handler as `Action{trigger, script_payload}`. This
/// is how every handler travels; the string-typed `scroll_on_end_reached` /
/// `on_double_tap` / `on_long_press` fields are deprecated and never written.
fn push_script_action(node: &mut UINode, trigger: &str, script: &str) {
    let mut act = layout_rust_proto::Action::new();
    act.set_trigger(trigger);
    act.set_script_payload(script);
    node.actions_mut().push(act);
}

/// Render-time warnings already emitted, so a handler repeated across every
/// row of a list -- or an expression repeated across every request -- renders
/// one line rather than one per occurrence.
static REPORTED_RENDER_WARNINGS: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashSet<String>>,
> = std::sync::OnceLock::new();

/// How many distinct render-time warnings this process has printed; tests
/// read it to check that a defect was reported, not just tolerated.
static RENDER_WARNINGS_EMITTED: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// Prints `message` to stderr the first time `key` is seen in this process.
///
/// The renderer's diagnostics channel for layouts that are wrong but
/// renderable: the page still comes out, and the operator's log says what
/// was dropped or rewritten and why. A key names the defect precisely
/// enough (route, node, expression id) that two different defects never
/// share one.
pub(crate) fn warn_once(key: String, message: &str) {
    let set = REPORTED_RENDER_WARNINGS.get_or_init(|| std::sync::Mutex::new(Default::default()));
    if let Ok(mut guard) = set.lock() {
        if !guard.insert(key) {
            return;
        }
    }
    RENDER_WARNINGS_EMITTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    eprintln!("{message}");
}

/// The number of distinct render-time warnings printed so far by this
/// process (see [`warn_once`]).
pub fn render_warnings_emitted() -> usize {
    RENDER_WARNINGS_EMITTED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Locates a file under `tools/testing/testdata/` for a unit test.
///
/// Cargo runs tests with the crate directory as CWD, bazel runs them from a
/// runfiles tree, and `bin/aether` runs them from the project root, so the
/// path has to be discovered rather than assumed. Mirrors the resolution
/// used by `core/src/ast_evaluator.rs::test_shared_expression_vectors`.
#[cfg(test)]
pub(crate) fn locate_shared_testdata(file_name: &str) -> std::path::PathBuf {
    for prefix in ["", "../", "../../", "../../../", "../../../../"] {
        let candidate =
            std::path::PathBuf::from(format!("{}tools/testing/testdata/{}", prefix, file_name));
        if candidate.exists() {
            return candidate;
        }
    }

    if let Ok(srcdir) = std::env::var("TEST_SRCDIR") {
        fn find_file_recursive(dir: &std::path::Path, target: &str) -> Option<std::path::PathBuf> {
            if let Ok(entries) = std::fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        if let Some(found) = find_file_recursive(&path, target) {
                            return Some(found);
                        }
                    } else if path.file_name().and_then(|n| n.to_str()) == Some(target) {
                        return Some(path);
                    }
                }
            }
            None
        }
        if let Some(found) = find_file_recursive(std::path::Path::new(&srcdir), file_name) {
            return found;
        }
    }

    panic!(
        "Could not locate tools/testing/testdata/{} from {:?}. If this is a \
         bazel run, add it to the test target's `data`.",
        file_name,
        std::env::current_dir()
    );
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;

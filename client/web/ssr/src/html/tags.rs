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

#[inline]
pub fn semantic_tag_to_html(tag: layout_rust_proto::SemanticTag) -> Option<&'static str> {
    use layout_rust_proto::SemanticTag;
    match tag {
        SemanticTag::Div => Some("div"),
        SemanticTag::Main => Some("main"),
        SemanticTag::Header => Some("header"),
        SemanticTag::Footer => Some("footer"),
        SemanticTag::Nav => Some("nav"),
        SemanticTag::Section => Some("section"),
        SemanticTag::Article => Some("article"),
        SemanticTag::Aside => Some("aside"),
        SemanticTag::Address => Some("address"),
        SemanticTag::Hgroup => Some("hgroup"),
        SemanticTag::Search => Some("search"),
        SemanticTag::Form => Some("form"),
        SemanticTag::Fieldset => Some("fieldset"),
        SemanticTag::Legend => Some("legend"),
        SemanticTag::Span => Some("span"),
        SemanticTag::P => Some("p"),
        SemanticTag::Blockquote => Some("blockquote"),
        SemanticTag::Pre => Some("pre"),
        SemanticTag::Code => Some("code"),
        SemanticTag::H1 => Some("h1"),
        SemanticTag::H2 => Some("h2"),
        SemanticTag::H3 => Some("h3"),
        SemanticTag::H4 => Some("h4"),
        SemanticTag::H5 => Some("h5"),
        SemanticTag::H6 => Some("h6"),
        SemanticTag::Strong => Some("strong"),
        SemanticTag::B => Some("b"),
        SemanticTag::Em => Some("em"),
        SemanticTag::I => Some("i"),
        SemanticTag::U => Some("u"),
        SemanticTag::S => Some("s"),
        SemanticTag::Del => Some("del"),
        SemanticTag::Ins => Some("ins"),
        SemanticTag::Small => Some("small"),
        SemanticTag::Mark => Some("mark"),
        SemanticTag::Kbd => Some("kbd"),
        SemanticTag::Samp => Some("samp"),
        SemanticTag::Var => Some("var"),
        SemanticTag::Abbr => Some("abbr"),
        SemanticTag::Cite => Some("cite"),
        SemanticTag::Dfn => Some("dfn"),
        SemanticTag::Time => Some("time"),
        SemanticTag::Data => Some("data"),
        SemanticTag::Sub => Some("sub"),
        SemanticTag::Sup => Some("sup"),
        SemanticTag::Q => Some("q"),
        SemanticTag::Wbr => Some("wbr"),
        SemanticTag::Bdi => Some("bdi"),
        SemanticTag::Bdo => Some("bdo"),
        SemanticTag::Ruby => Some("ruby"),
        SemanticTag::Rt => Some("rt"),
        SemanticTag::Rp => Some("rp"),
        SemanticTag::Br => Some("br"),
        SemanticTag::Hr => Some("hr"),
        SemanticTag::Ul => Some("ul"),
        SemanticTag::Ol => Some("ol"),
        SemanticTag::Li => Some("li"),
        SemanticTag::Dl => Some("dl"),
        SemanticTag::Dt => Some("dt"),
        SemanticTag::Dd => Some("dd"),
        SemanticTag::Dialog => Some("dialog"),
        SemanticTag::Details => Some("details"),
        SemanticTag::Summary => Some("summary"),
        SemanticTag::Progress => Some("progress"),
        SemanticTag::Meter => Some("meter"),
        SemanticTag::Output => Some("output"),
        SemanticTag::Label => Some("label"),
        SemanticTag::Datalist => Some("datalist"),
        SemanticTag::Optgroup => Some("optgroup"),
        SemanticTag::Option => Some("option"),
        SemanticTag::Textarea => Some("textarea"),
        SemanticTag::Select => Some("select"),
        SemanticTag::Table => Some("table"),
        SemanticTag::Thead => Some("thead"),
        SemanticTag::Tbody => Some("tbody"),
        SemanticTag::Tfoot => Some("tfoot"),
        SemanticTag::Tr => Some("tr"),
        SemanticTag::Th => Some("th"),
        SemanticTag::Td => Some("td"),
        SemanticTag::Caption => Some("caption"),
        SemanticTag::Colgroup => Some("colgroup"),
        SemanticTag::Col => Some("col"),
        SemanticTag::A => Some("a"),
        SemanticTag::Img => Some("img"),
        SemanticTag::Video => Some("video"),
        SemanticTag::Audio => Some("audio"),
        SemanticTag::Iframe => Some("iframe"),
        SemanticTag::Canvas => Some("canvas"),
        SemanticTag::Figure => Some("figure"),
        SemanticTag::Figcaption => Some("figcaption"),
        SemanticTag::Menu => Some("menu"),
        SemanticTag::Picture => Some("picture"),
        SemanticTag::Source => Some("source"),
        SemanticTag::Math => Some("math"),
        SemanticTag::Template => Some("template"),
        SemanticTag::Slot => Some("slot"),
        SemanticTag::Html => Some("html"),
        SemanticTag::Head => Some("head"),
        SemanticTag::Body => Some("body"),
        SemanticTag::Title => Some("title"),
        SemanticTag::Style => Some("style"),
        SemanticTag::Button => Some("button"),
        SemanticTag::Input => Some("input"),
        SemanticTag::Track => Some("track"),
        SemanticTag::Map => Some("map"),
        SemanticTag::Area => Some("area"),
        SemanticTag::Embed => Some("embed"),
        SemanticTag::Object => Some("object"),
        SemanticTag::Param => Some("param"),
        _ => None,
    }
}

/// Semantic `BOX` tags laid out as `.ae-block` (a flex column whose children
/// do not shrink) instead of the browser's block flow, which mobile cannot
/// reproduce. Lists, tables, `details`, `fieldset` and form-control tags keep
/// their HTML layout. Mirrored by `Kind::Block` in `core/src/computed.rs`
/// (`core/layout_solver/README.md` §7).
#[inline]
pub fn is_block_layout_tag(tag: layout_rust_proto::SemanticTag) -> bool {
    use layout_rust_proto::SemanticTag;
    matches!(
        tag,
        SemanticTag::Main
            | SemanticTag::Header
            | SemanticTag::Footer
            | SemanticTag::Nav
            | SemanticTag::Section
            | SemanticTag::Article
            | SemanticTag::Aside
            | SemanticTag::Address
            | SemanticTag::Hgroup
            | SemanticTag::Search
            | SemanticTag::Form
            | SemanticTag::Blockquote
            | SemanticTag::Figure
            | SemanticTag::A
    )
}

/// Whether `node` is a plain `<div>`, which lays out as a block (`.ae-block`) when it has no
/// authored `display`. Mirrors `is_plain_block_div` in `core/src/computed.rs`.
pub fn is_plain_block_div(node: &layout_rust_proto::UINodeView<'_>) -> bool {
    node.semantic_tag() == layout_rust_proto::SemanticTag::Div
}

/// Whether `tag` is part of an HTML table (`<table>` through `<col>`), whose
/// layout is the browser's table layout rather than a stack's flex layout.
#[inline]
pub fn is_table_part_tag(tag: layout_rust_proto::SemanticTag) -> bool {
    use layout_rust_proto::SemanticTag;
    matches!(
        tag,
        SemanticTag::Table
            | SemanticTag::Thead
            | SemanticTag::Tbody
            | SemanticTag::Tfoot
            | SemanticTag::Tr
            | SemanticTag::Th
            | SemanticTag::Td
            | SemanticTag::Caption
            | SemanticTag::Colgroup
            | SemanticTag::Col
    )
}

/// Whether `role` is the role a table part or anchor already has by being that
/// HTML element (`<table>` is a `table`, `<tbody>` a `rowgroup`, `<tr>` a
/// `row`, `<td>` a `cell`, `<a>` a `link`), so writing it out would only
/// repeat it on every row.
pub(in crate::html) fn is_implicit_table_role(
    tag: layout_rust_proto::SemanticTag,
    role: &str,
) -> bool {
    use layout_rust_proto::SemanticTag;
    matches!(
        (tag, role),
        (SemanticTag::Table, "table")
            | (SemanticTag::Thead | SemanticTag::Tbody | SemanticTag::Tfoot, "rowgroup")
            | (SemanticTag::Tr, "row")
            | (SemanticTag::Td, "cell")
            | (SemanticTag::A, "link")
    )
}

/// The `drawer_direction` values the class sheet knows. The proto carries a
/// free string, so anything else -- including a value with a space, which
/// would read as a second class -- falls back to the default.
pub(in crate::html) fn drawer_direction_class_suffix(direction: &str) -> &'static str {
    match direction {
        "right" => "right",
        "top" => "top",
        "bottom" => "bottom",
        "start" => "start",
        "end" => "end",
        _ => "left",
    }
}

/// The `object-fit` keywords CSS defines (plus `stretch`, which the Image
/// arm already reads as `fill`). `media_object_fit` is a free proto string
/// written into a `style` attribute; an unknown value is the default.
pub(in crate::html) fn object_fit_keyword(value: &str) -> &'static str {
    match value {
        "contain" => "contain",
        "fill" | "stretch" => "fill",
        "none" => "none",
        "scale-down" => "scale-down",
        _ => "cover",
    }
}

/// Maps the typed input kind back to the HTML `type` attribute value.
///
/// Returns `None` for `UNSPECIFIED`, which is the signal that the author never
/// said anything and the caller should apply its own default.
#[inline]
pub(in crate::html) fn input_type_to_html(t: layout_rust_proto::InputType) -> Option<&'static str> {
    use layout_rust_proto::InputType;
    match t {
        InputType::Text => Some("text"),
        InputType::Password => Some("password"),
        InputType::Email => Some("email"),
        InputType::Number => Some("number"),
        InputType::Phone => Some("tel"),
        InputType::Url => Some("url"),
        InputType::Search => Some("search"),
        InputType::Date => Some("date"),
        InputType::Time => Some("time"),
        InputType::DateTime => Some("datetime-local"),
        InputType::Color => Some("color"),
        InputType::File => Some("file"),
        _ => None,
    }
}

/// Maps the typed capitalization behaviour back to the HTML
/// `autocapitalize` attribute value, or `None` when nothing was authored.
#[inline]
pub(in crate::html) fn text_capitalization_to_html(
    t: layout_rust_proto::TextCapitalization,
) -> Option<&'static str> {
    use layout_rust_proto::TextCapitalization;
    match t {
        TextCapitalization::None => Some("none"),
        TextCapitalization::Sentences => Some("sentences"),
        TextCapitalization::Words => Some("words"),
        TextCapitalization::Characters => Some("characters"),
        _ => None,
    }
}

/// Maps the typed marker glyph back to the HTML `type` attribute value.
///
/// The ordered and unordered vocabularies share the attribute, which is why a
/// single enum covers both. `None` round-trips the `type="none"` the
/// transcoder accepts, so the emitted HTML matches what the author wrote.
#[inline]
pub(in crate::html) fn list_marker_style_to_html(
    s: layout_rust_proto::ListMarkerStyle,
) -> Option<&'static str> {
    use layout_rust_proto::ListMarkerStyle;
    match s {
        ListMarkerStyle::Decimal => Some("1"),
        ListMarkerStyle::LowerAlpha => Some("a"),
        ListMarkerStyle::UpperAlpha => Some("A"),
        ListMarkerStyle::LowerRoman => Some("i"),
        ListMarkerStyle::UpperRoman => Some("I"),
        ListMarkerStyle::Disc => Some("disc"),
        ListMarkerStyle::Circle => Some("circle"),
        ListMarkerStyle::Square => Some("square"),
        ListMarkerStyle::None => Some("none"),
        _ => None,
    }
}

/// Maps the typed form submission encoding to its HTML `enctype` /
/// `formenctype` string.
///
/// `JSON` (and unset) render no attribute: browsers only accept the three HTML
/// encodings on `<form enctype>` and `<button formenctype>`, and Aether's web
/// runtime intercepts form submission when an action is attached anyway.
#[inline]
pub(in crate::html) fn form_enc_type_to_html(
    enc: layout_rust_proto::FormEncType,
) -> Option<&'static str> {
    use layout_rust_proto::FormEncType;
    match enc {
        FormEncType::UrlEncoded => Some("application/x-www-form-urlencoded"),
        FormEncType::Multipart => Some("multipart/form-data"),
        FormEncType::TextPlain => Some("text/plain"),
        _ => None,
    }
}

/// Maps the typed loading strategy back to the HTML `loading` attribute value.
///
/// Returns `None` for `UNSPECIFIED` so the caller can apply its own heuristic.
#[inline]
pub(in crate::html) fn loading_strategy_to_html(
    s: layout_rust_proto::LoadingStrategy,
) -> Option<&'static str> {
    use layout_rust_proto::LoadingStrategy;
    match s {
        LoadingStrategy::Eager => Some("eager"),
        LoadingStrategy::Lazy => Some("lazy"),
        _ => None,
    }
}

/// Maps the typed buffering hint back to the HTML `preload` attribute value.
#[inline]
pub(in crate::html) fn media_preload_to_html(
    p: layout_rust_proto::MediaPreload,
) -> Option<&'static str> {
    use layout_rust_proto::MediaPreload;
    match p {
        MediaPreload::None => Some("none"),
        MediaPreload::Metadata => Some("metadata"),
        MediaPreload::Auto => Some("auto"),
        _ => None,
    }
}

/// Maps the typed credential mode back to the HTML `crossorigin` value.
#[inline]
pub(in crate::html) fn cross_origin_to_html(
    m: layout_rust_proto::CrossOriginMode,
) -> Option<&'static str> {
    use layout_rust_proto::CrossOriginMode;
    match m {
        CrossOriginMode::Anonymous => Some("anonymous"),
        CrossOriginMode::UseCredentials => Some("use-credentials"),
        _ => None,
    }
}

/// Maps the typed referrer policy back to the HTML `referrerpolicy` value.
#[inline]
pub(in crate::html) fn referrer_policy_to_html(
    p: layout_rust_proto::ReferrerPolicy,
) -> Option<&'static str> {
    use layout_rust_proto::ReferrerPolicy;
    match p {
        ReferrerPolicy::NoReferrer => Some("no-referrer"),
        ReferrerPolicy::NoReferrerWhenDowngrade => Some("no-referrer-when-downgrade"),
        ReferrerPolicy::Origin => Some("origin"),
        ReferrerPolicy::OriginWhenCrossOrigin => Some("origin-when-cross-origin"),
        ReferrerPolicy::SameOrigin => Some("same-origin"),
        ReferrerPolicy::StrictOrigin => Some("strict-origin"),
        ReferrerPolicy::StrictOriginWhenCrossOrigin => Some("strict-origin-when-cross-origin"),
        ReferrerPolicy::UnsafeUrl => Some("unsafe-url"),
        _ => None,
    }
}

/// Maps the typed fetch priority back to the HTML `fetchpriority` value.
#[inline]
pub(in crate::html) fn fetch_priority_to_html(
    p: layout_rust_proto::FetchPriority,
) -> Option<&'static str> {
    use layout_rust_proto::FetchPriority;
    match p {
        FetchPriority::High => Some("high"),
        FetchPriority::Low => Some("low"),
        FetchPriority::Auto => Some("auto"),
        _ => None,
    }
}

/// Maps the typed target context back to the HTML `target` keyword.
#[inline]
pub(in crate::html) fn target_context_to_html(
    t: layout_rust_proto::TargetContext,
) -> Option<&'static str> {
    use layout_rust_proto::TargetContext;
    match t {
        TargetContext::Current => Some("_self"),
        TargetContext::New => Some("_blank"),
        _ => None,
    }
}

/// Maps the typed prefetch strategy back to the `ae-prefetch` value.
///
/// `UNSPECIFIED` emits nothing, which is what lets the runtime fall back to
/// the application default. That is a different outcome from `NONE`, which
/// disables prefetching outright and therefore does have to be emitted.
///
/// Always the canonical spelling. `eager`, `render`, `intent` and friends are
/// accepted at authoring time but normalized away here, so the runtime only
/// ever has three tokens to match.
///
/// Crate-visible for the same reason as `screen_transition_to_html`: the
/// action-JSON serializer in `expr.rs` emits these same tokens to mobile.
#[inline]
pub(in crate::html) fn prefetch_strategy_to_html(
    s: layout_rust_proto::PrefetchStrategy,
) -> Option<&'static str> {
    use layout_rust_proto::PrefetchStrategy;
    match s {
        PrefetchStrategy::None => Some("none"),
        PrefetchStrategy::Hover => Some("hover"),
        PrefetchStrategy::Viewport => Some("viewport"),
        _ => None,
    }
}

/// Maps the typed screen transition back to its runtime token.
///
/// `UNSPECIFIED` emits nothing, which lets the client infer a direction from
/// route depth. `NONE` is emitted, because "no animation" is a choice.
///
/// Crate-visible because the action-JSON serializer in `expr.rs` emits the
/// same tokens to the mobile clients. One mapper, so the two cannot drift.
#[inline]
pub(in crate::html) fn screen_transition_to_html(
    t: layout_rust_proto::ScreenTransition,
) -> Option<&'static str> {
    use layout_rust_proto::ScreenTransition;
    match t {
        ScreenTransition::Fade => Some("fade"),
        ScreenTransition::SlideLeft => Some("slide-left"),
        ScreenTransition::SlideRight => Some("slide-right"),
        ScreenTransition::Zoom => Some("zoom"),
        ScreenTransition::None => Some("none"),
        _ => None,
    }
}

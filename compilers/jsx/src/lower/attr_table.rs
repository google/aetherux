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

//! The attribute table (Stage 5.3): what each attribute of the primitives
//! means once its value is text.
//!
//! [`ATTRS`] is one row per spelling, in byte order, so [`lookup`] is a
//! binary search; a row is the name and a [`Set`] -- the *kind* of value the
//! attribute takes (text, HTML boolean presence, a whole number, a number, a
//! word from a vocabulary) and the field write that value means. The kind is
//! what turns a value outside it into a finding instead of silence: a number
//! that does not parse and a word outside a [`Vocab`] are both `AE1066`, and
//! the vocabulary's words and the text the finding lists them with sit in the
//! same row, so the match and the message cannot drift. Attributes with rules
//! of their own -- a node-type dispatch, compiler state, a diagnostic of their
//! own -- are [`Set::Custom`] and live as methods in `attrs.rs`, which is also
//! where the table is applied (`apply_attribute_kv`) and where a name with no
//! row goes (`apply_untyped_attribute`: `data-*`, the HTML passthrough, a
//! component's own props).
//!
//! The rows replaced a 1,200-line `match name { .. }` arm for arm; every
//! spelling that match handled is a row (pinned by
//! `table_covers_every_name_the_match_handled`), and the goldens did not
//! move. The one behaviour that did: a number that does not parse
//! (`rows="many"`, `start="not-a-number"`) used to be dropped without a word
//! and is now `AE1066` like a word outside a vocabulary (D4).

use super::*;
use aether_style_kv::CssKeyword;
use layout_rust_proto::{
    A11YLiveMode, ComponentSize, ComponentVariant, EnterKeyHint, FormEncType, InputMode,
    LayoutDirection, SyncTriggerType,
};
use Set::{BareText, Bool, Custom, Enum, Int, Number, Number32, Text};

/// A static attribute as the table receives it: the name as written (after
/// `apply_attribute`'s alias map), its text, and where it starts in the
/// source, for a finding.
#[derive(Clone, Copy)]
pub(super) struct StaticAttr<'s> {
    pub name: &'s str,
    pub value: &'s str,
    pub span_start: u32,
}

/// What an attribute's text means. The kind decides how the text is read and
/// what a value outside the kind is; the function is the write.
pub(super) enum Set {
    /// The text as written.
    Text(fn(&mut UINodeMut<'_>, &str)),
    /// The text, with the bare form read as `bare`: a valueless attribute
    /// (`<img alt>`, `<a download>`, `<div popover>`) reaches the table as
    /// the string `"true"` and `alt=""` as the empty string, and HTML gives
    /// both the same meaning, which is never the word "true".
    BareText { bare: &'static str, set: fn(&mut UINodeMut<'_>, &str) },
    /// HTML boolean presence (`attr_bool`): present is true, and only an
    /// explicit veto (`"false"`, `"0"`) is false.
    Bool(fn(&mut UINodeMut<'_>, bool)),
    /// A whole number (`i32`); anything else is `AE1066`.
    Int(fn(&mut UINodeMut<'_>, i32)),
    /// A number (`f64`); anything else is `AE1066`.
    Number(fn(&mut UINodeMut<'_>, f64)),
    /// A number for a `float` field on the wire, parsed as `f32` from the
    /// text rather than narrowed from an `f64` (double rounding).
    Number32(fn(&mut UINodeMut<'_>, f32)),
    /// One word of a vocabulary; anything else is `AE1066` listing the words.
    Enum(&'static Vocab),
    /// An attribute with rules of its own: a node-type dispatch, compiler
    /// state, or a finding that is not `AE1066`. The method is in `attrs.rs`.
    Custom(fn(&mut Lowerer<'_>, &mut UINodeMut<'_>, StaticAttr<'_>)),
}

/// The vocabulary of an enumerated attribute: each accepted spelling group
/// with the write it means, and the text `AE1066` lists the words with.
pub(super) struct Vocab {
    /// The attribute as the finding names it, whichever spelling was written.
    pub name: &'static str,
    /// Spellings that mean the same write, and that write. The write is
    /// handed the text as written, for the rows that carry it through as
    /// well (`dir`).
    pub words: &'static [(&'static [&'static str], fn(&mut UINodeMut<'_>, &str))],
    /// The accepted words as the finding says them ("primary, secondary,
    /// outline, ghost and destructive").
    pub accepted: &'static str,
    /// Whether spellings match ASCII case-insensitively, as HTML matches
    /// `inputmode` and `enterkeyhint`.
    pub fold_case: bool,
}

impl Vocab {
    /// The write `value` means, or `None` for a word outside the vocabulary.
    pub fn write_for(&self, value: &str) -> Option<fn(&mut UINodeMut<'_>, &str)> {
        self.words
            .iter()
            .find(|(spellings, _)| {
                spellings.iter().any(|w| {
                    if self.fold_case {
                        w.eq_ignore_ascii_case(value)
                    } else {
                        *w == value
                    }
                })
            })
            .map(|(_, write)| *write)
    }
}

/// The row for `name`, if the primitives type it.
pub(super) fn lookup(name: &str) -> Option<&'static Set> {
    ATTRS.binary_search_by(|(row, _)| (*row).cmp(name)).ok().map(|i| &ATTRS[i].1)
}

// ---------------------------------------------------------------------------
// Vocabularies.
// ---------------------------------------------------------------------------

#[rustfmt::skip]
static VARIANT: Vocab = Vocab {
    name: "variant",
    words: &[
        (&["primary"], |n, _| n.set_variant(ComponentVariant::Primary)),
        (&["secondary"], |n, _| n.set_variant(ComponentVariant::Secondary)),
        (&["outline"], |n, _| n.set_variant(ComponentVariant::Outline)),
        (&["ghost"], |n, _| n.set_variant(ComponentVariant::Ghost)),
        (&["destructive"], |n, _| n.set_variant(ComponentVariant::Destructive)),
    ],
    accepted: "primary, secondary, outline, ghost and destructive",
    fold_case: false,
};

fn apply_icon_named_size(n: &mut UINodeMut<'_>, dp: f32) {
    if n.r#type() == NodeType::Icon {
        let mut ls = n.layout_style_mut();
        ls.width_mut().set_dp(dp);
        ls.height_mut().set_dp(dp);
        ls.text_style_mut().font_size_mut().set_dp(dp);
    }
}

#[rustfmt::skip]
static SIZE: Vocab = Vocab {
    name: "size",
    words: &[
        (&["xs"], |n, _| { n.set_size(ComponentSize::Xs); apply_icon_named_size(n, 14.0); }),
        (&["sm", "small"], |n, _| { n.set_size(ComponentSize::Sm); apply_icon_named_size(n, 16.0); }),
        (&["md"], |n, _| { n.set_size(ComponentSize::Md); apply_icon_named_size(n, 20.0); }),
        (&["lg", "large"], |n, _| { n.set_size(ComponentSize::Lg); apply_icon_named_size(n, 24.0); }),
        (&["xl"], |n, _| { n.set_size(ComponentSize::Xl); apply_icon_named_size(n, 32.0); }),
    ],
    accepted: "xs, sm, md, lg and xl",
    fold_case: false,
};

#[rustfmt::skip]
static A11Y_LIVE: Vocab = Vocab {
    name: "a11yLive",
    words: &[
        (&["polite"], |n, _| n.set_a11y_live(A11YLiveMode::A11YLivePolite)),
        (&["assertive"], |n, _| n.set_a11y_live(A11YLiveMode::A11YLiveAssertive)),
        (&["off", "none"], |n, _| n.set_a11y_live(A11YLiveMode::A11YLiveNone)),
    ],
    accepted: "polite, assertive and off",
    fold_case: false,
};

/// `dir` is typed for every client (`LayoutDirection::Ltr`, `Rtl`, `Auto`);
/// `auto` resolves direction from first-strong character content (UAX #9).
#[rustfmt::skip]
static DIR: Vocab = Vocab {
    name: "dir",
    words: &[
        (&["rtl"], |n, _| n.layout_style_mut().set_layout_direction(LayoutDirection::Rtl)),
        (&["ltr"], |n, _| n.layout_style_mut().set_layout_direction(LayoutDirection::Ltr)),
        (&["auto"], |n, _| n.layout_style_mut().set_layout_direction(LayoutDirection::Auto)),
    ],
    accepted: "ltr, rtl and auto",
    fold_case: false,
};

/// "on" is the legacy spelling of "sentences"; both HTML and UIKit treat it
/// that way.
#[rustfmt::skip]
static AUTO_CAPITALIZE: Vocab = Vocab {
    name: "autoCapitalize",
    words: &[
        (&["none", "off"], |n, _| n.set_text_capitalization(TextCapitalization::None)),
        (&["sentences", "on"], |n, _| n.set_text_capitalization(TextCapitalization::Sentences)),
        (&["words"], |n, _| n.set_text_capitalization(TextCapitalization::Words)),
        (&["characters"], |n, _| n.set_text_capitalization(TextCapitalization::Characters)),
    ],
    accepted: "none (off), sentences (on), words and characters",
    fold_case: false,
};

#[rustfmt::skip]
static FACING: Vocab = Vocab {
    name: "facing",
    words: &[
        (&["front", "user", "selfie"], |n, _| n.set_camera_facing(layout_rust_proto::CameraFacing::Front)),
        (&["back", "environment", "rear"], |n, _| n.set_camera_facing(layout_rust_proto::CameraFacing::Back)),
    ],
    accepted: "front (user, selfie) and back (environment, rear)",
    fold_case: false,
};

#[rustfmt::skip]
static LOADING: Vocab = Vocab {
    name: "loading",
    words: &[
        (&["eager"], |n, _| n.set_loading_strategy(LoadingStrategy::Eager)),
        (&["lazy"], |n, _| n.set_loading_strategy(LoadingStrategy::Lazy)),
    ],
    accepted: "eager and lazy",
    fold_case: false,
};

/// A bare `preload` (which reaches the table as "true") is HTML's
/// empty-string state: auto.
#[rustfmt::skip]
static PRELOAD: Vocab = Vocab {
    name: "preload",
    words: &[
        (&["none"], |n, _| n.set_media_preload(MediaPreload::None)),
        (&["metadata"], |n, _| n.set_media_preload(MediaPreload::Metadata)),
        (&["auto", "", "true"], |n, _| n.set_media_preload(MediaPreload::Auto)),
    ],
    accepted: "none, metadata and auto",
    fold_case: false,
};

/// A bare `crossorigin` with no value (which reaches the table as "true")
/// means anonymous.
#[rustfmt::skip]
static CROSSORIGIN: Vocab = Vocab {
    name: "crossorigin",
    words: &[
        (&["anonymous", "", "true"], |n, _| n.set_cross_origin_mode(CrossOriginMode::Anonymous)),
        (&["use-credentials"], |n, _| n.set_cross_origin_mode(CrossOriginMode::UseCredentials)),
    ],
    accepted: "anonymous (or bare) and use-credentials",
    fold_case: false,
};

/// The empty string is HTML's "no policy named here", and writes nothing.
#[rustfmt::skip]
static REFERRERPOLICY: Vocab = Vocab {
    name: "referrerpolicy",
    words: &[
        (&["no-referrer"], |n, _| n.set_referrer_policy(ReferrerPolicy::NoReferrer)),
        (&["no-referrer-when-downgrade"], |n, _| n.set_referrer_policy(ReferrerPolicy::NoReferrerWhenDowngrade)),
        (&["origin"], |n, _| n.set_referrer_policy(ReferrerPolicy::Origin)),
        (&["origin-when-cross-origin"], |n, _| n.set_referrer_policy(ReferrerPolicy::OriginWhenCrossOrigin)),
        (&["same-origin"], |n, _| n.set_referrer_policy(ReferrerPolicy::SameOrigin)),
        (&["strict-origin"], |n, _| n.set_referrer_policy(ReferrerPolicy::StrictOrigin)),
        (&["strict-origin-when-cross-origin"], |n, _| n.set_referrer_policy(ReferrerPolicy::StrictOriginWhenCrossOrigin)),
        (&["unsafe-url"], |n, _| n.set_referrer_policy(ReferrerPolicy::UnsafeUrl)),
        (&[""], |_, _| {}),
    ],
    accepted: "no-referrer, no-referrer-when-downgrade, origin, origin-when-cross-origin, same-origin, strict-origin, strict-origin-when-cross-origin and unsafe-url",
    fold_case: false,
};

#[rustfmt::skip]
static FETCHPRIORITY: Vocab = Vocab {
    name: "fetchpriority",
    words: &[
        (&["high"], |n, _| n.set_fetch_priority(FetchPriority::High)),
        (&["low"], |n, _| n.set_fetch_priority(FetchPriority::Low)),
        (&["auto"], |n, _| n.set_fetch_priority(FetchPriority::Auto)),
    ],
    accepted: "high, low and auto",
    fold_case: false,
};

/// Not gated on node type: `target` is a form attribute as well as a link
/// attribute, and both mean the same thing. `_parent`, `_top` and frame names
/// have no native form, and were never carried to the web either.
#[rustfmt::skip]
static TARGET: Vocab = Vocab {
    name: "target",
    words: &[
        (&["_self"], |n, _| n.set_target_context(TargetContext::Current)),
        (&["_blank"], |n, _| n.set_target_context(TargetContext::New)),
    ],
    accepted: "_self and _blank (frame targets have no native form)",
    fold_case: false,
};

/// Three strategies, several spellings. The aliases are all names a real
/// framework uses for the same idea, not invented synonyms: an author or an
/// LLM carrying a habit over from Next.js or Remix should land on the right
/// strategy rather than silently on none.
///
///   Remix:   none | intent | render | viewport
///   Next.js: prefetch={false} | prefetch | prefetch={true}
///   HTML:    loading="eager"
///
/// `intent` is Remix's name for hover-or-focus. `render` maps to VIEWPORT
/// because VIEWPORT is the most aggressive strategy Aether has; if
/// PREFETCH_STRATEGY_RENDER is ever added, that word moves and nothing else
/// changes. A bare `prefetch` arrives as "true" and means VIEWPORT, matching
/// Next.js's `prefetch={true}` -- and it has to mean something stronger than
/// HOVER, because HOVER is already what an absent attribute resolves to,
/// which would make writing `prefetch` a no-op.
#[rustfmt::skip]
static PREFETCH: Vocab = Vocab {
    name: PROP_PREFETCH,
    words: &[
        (&["none", "false"], |n, _| n.set_prefetch_strategy(PrefetchStrategy::None)),
        (&["hover", "intent"], |n, _| n.set_prefetch_strategy(PrefetchStrategy::Hover)),
        (&["viewport", "eager", "render", "true", ""], |n, _| n.set_prefetch_strategy(PrefetchStrategy::Viewport)),
    ],
    accepted: "none (false), hover (intent) and viewport (eager, render, or bare)",
    fold_case: false,
};

#[rustfmt::skip]
static SYNC_TRIGGER: Vocab = Vocab {
    name: "syncTrigger",
    words: &[
        (&["always", "change", "onChange", "input", "keystroke"], |n, _| n.set_input_sync_trigger(SyncTriggerType::Always)),
        (&["commit", "onCommit", "blur", "onBlur", "submit"], |n, _| n.set_input_sync_trigger(SyncTriggerType::OnCommit)),
    ],
    accepted: "onChange (always, change, input, keystroke) and onBlur (commit, blur, submit)",
    fold_case: false,
};

#[rustfmt::skip]
static INPUT_MODE: Vocab = Vocab {
    name: "inputMode",
    words: &[
        (&["none"], |n, _| n.set_input_mode(InputMode::None)),
        (&["text"], |n, _| n.set_input_mode(InputMode::Text)),
        (&["decimal"], |n, _| n.set_input_mode(InputMode::Decimal)),
        (&["numeric"], |n, _| n.set_input_mode(InputMode::Numeric)),
        (&["tel"], |n, _| n.set_input_mode(InputMode::Tel)),
        (&["search"], |n, _| n.set_input_mode(InputMode::Search)),
        (&["email"], |n, _| n.set_input_mode(InputMode::Email)),
        (&["url"], |n, _| n.set_input_mode(InputMode::Url)),
    ],
    accepted: "none, text, decimal, numeric, tel, search, email and url",
    fold_case: true,
};

#[rustfmt::skip]
static ENTER_KEY_HINT: Vocab = Vocab {
    name: "enterKeyHint",
    words: &[
        (&["enter"], |n, _| n.set_enter_key_hint(EnterKeyHint::Enter)),
        (&["done"], |n, _| n.set_enter_key_hint(EnterKeyHint::Done)),
        (&["go"], |n, _| n.set_enter_key_hint(EnterKeyHint::Go)),
        (&["next"], |n, _| n.set_enter_key_hint(EnterKeyHint::Next)),
        (&["previous"], |n, _| n.set_enter_key_hint(EnterKeyHint::Previous)),
        (&["search"], |n, _| n.set_enter_key_hint(EnterKeyHint::Search)),
        (&["send"], |n, _| n.set_enter_key_hint(EnterKeyHint::Send)),
    ],
    accepted: "enter, done, go, next, previous, search and send",
    fold_case: true,
};

#[rustfmt::skip]
static FORM_ENC_TYPE: Vocab = Vocab {
    name: "encType",
    words: &[
        (&["application/json", "json"], |n, _| n.set_form_enc_type(FormEncType::Json)),
        (&["application/x-www-form-urlencoded", "urlencoded"], |n, _| n.set_form_enc_type(FormEncType::UrlEncoded)),
        (&["multipart/form-data", "multipart"], |n, _| n.set_form_enc_type(FormEncType::Multipart)),
        (&["text/plain", "text"], |n, _| n.set_form_enc_type(FormEncType::TextPlain)),
    ],
    accepted: "application/json (json), application/x-www-form-urlencoded (urlencoded), multipart/form-data (multipart) and text/plain",
    fold_case: true,
};

// ---------------------------------------------------------------------------
// Writes with a body: the rows whose value means more than one field, or a
// field chosen by the node's type. Pure -- no compiler in reach.
// ---------------------------------------------------------------------------

fn passthrough_string(node: &mut UINodeMut<'_>, key: &str, value: &str) {
    let mut lv = LiteralValue::new();
    lv.set_string_value(value);
    node.html_passthrough_mut().insert(key, lv);
}

/// `width` / `height`: a layout dimension when the text is one, and the
/// intrinsic image size when it is a whole number of pixels (`300`, `300px`).
fn dimension(
    node: &mut UINodeMut<'_>,
    value: &str,
    write_dimension: fn(&mut UINodeMut<'_>, &str),
    set_pixels: fn(&mut UINodeMut<'_>, i32),
) {
    write_dimension(node, value);
    if let Ok(px) = value.trim().trim_end_matches("px").parse::<i32>() {
        set_pixels(node, px);
    }
}

/// `infiniteAnimation="name:color1:color2:durationMs"`, a two-stop
/// background-colour track alternating forever; with fewer than four parts,
/// the built-in pulse tracks.
fn infinite_animation(node: &mut UINodeMut<'_>, value: &str) {
    let parts: Vec<&str> = value.split(':').collect();
    let mut config = node.animation_mut();
    config.tracks_mut().clear();
    config.set_name(*parts.first().unwrap_or(&"shimmer"));
    config.set_repeat_mode(layout_rust_proto::AnimationRepeatMode::Infinite);
    config.set_repeat_count(-1);
    config.set_direction(layout_rust_proto::AnimationDirection::Alternate);
    config.set_curve("ease-in-out");
    let duration =
        if let Some(last) = parts.last() { last.parse::<i32>().unwrap_or(1500) } else { 1500 };
    config.set_duration_ms(duration);
    if parts.len() >= 4 {
        let mut track = layout_rust_proto::AnimationTrack::new();
        track
            .set_property(layout_rust_proto::AnimatedPropertyType::AnimatedPropertyBackgroundColor);
        track.set_property_name("background-color");
        for (offset, color) in [(0.0, parts[1]), (1.0, parts[2])] {
            let mut stop = layout_rust_proto::KeyframeStop::new();
            stop.set_offset(offset);
            stop.set_raw_value(color);
            aether_style_kv::write_color_value(color, || stop.color_value_mut());
            track.stops_mut().push(stop);
        }
        config.tracks_mut().push(track);
    } else {
        for t in crate::aether_web_ssr::get_builtin_animation_tracks("pulse") {
            config.tracks_mut().push(t);
        }
    }
}

/// `value` is three attributes: a gauge's number on a progress bar or a
/// meter, the text of an input, a picker or a slider, and otherwise a prop -- the
/// component's own on a custom node, the web's on a primitive.
fn value_attribute(node: &mut UINodeMut<'_>, value: &str, component_props: bool) {
    if node.r#type() == NodeType::Progress
        || node.semantic_tag() == SemanticTag::Progress
        || node.semantic_tag() == SemanticTag::Meter
    {
        if let Ok(v) = value.parse::<f64>() {
            node.set_progress_value(v);
            return;
        }
    }
    if (node.r#type() == NodeType::Input
        || node.r#type() == NodeType::Picker
        || node.r#type() == NodeType::Slider
        || node.r#type() == NodeType::Text)
        && node.semantic_tag() != SemanticTag::Option
    {
        node.set_text_value(value);
        return;
    }
    let mut lv = LiteralValue::new();
    lv.set_string_value(value);
    if component_props {
        node.component_props_mut().insert("value", lv);
    } else {
        node.html_passthrough_mut().insert("value", lv);
    }
}

fn parse_tailwind_spacing_css(suffix: &str, neg: bool) -> Option<String> {
    let sign = if neg { "-" } else { "" };
    if suffix == "px" {
        return Some(format!("{sign}1px"));
    }
    if suffix == "full" {
        return Some(format!("{sign}100%"));
    }
    if let Some(arb) = suffix.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        let trimmed = arb.trim();
        if !trimmed.is_empty() {
            return Some(if neg && !trimmed.starts_with('-') {
                format!("-{trimmed}")
            } else {
                trimmed.to_string()
            });
        }
        return None;
    }
    match suffix {
        "1/2" => return Some(format!("{sign}50%")),
        "1/3" => return Some(format!("{sign}33.333333%")),
        "2/3" => return Some(format!("{sign}66.666667%")),
        "1/4" | "2/8" => return Some(format!("{sign}25%")),
        "3/4" | "6/8" => return Some(format!("{sign}75%")),
        _ => {}
    }
    if let Ok(n) = suffix.parse::<f32>() {
        if n.is_finite() && n >= 0.0 {
            let px = if neg { -(n * 4.0) } else { n * 4.0 };
            return Some(format!("{px}px"));
        }
    }
    None
}

fn parse_tailwind_radius_css(suffix: Option<&str>) -> Option<String> {
    match suffix {
        None => Some("4px".to_string()),
        Some("none") => Some("0px".to_string()),
        Some("sm") => Some("2px".to_string()),
        Some("md") => Some("6px".to_string()),
        Some("lg") => Some("8px".to_string()),
        Some("xl") => Some("12px".to_string()),
        Some("2xl") => Some("16px".to_string()),
        Some("3xl") => Some("24px".to_string()),
        Some("full") => Some("9999px".to_string()),
        Some(s) => s
            .strip_prefix('[')
            .and_then(|v| v.strip_suffix(']'))
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string),
    }
}

fn apply_tailwind_border_side(node: &mut UINodeMut<'_>, prop_prefix: &str, rest: Option<&str>) {
    let apply_kv = |node: &mut UINodeMut<'_>, k: &str, v: &str| {
        aether_style_kv::apply_layout_style_kv(
            node.layout_style_mut(),
            k,
            v,
            aether_style_kv::UntypedPolicy::Drop,
        );
    };
    match rest {
        None => apply_kv(node, &format!("{prop_prefix}Width"), "1px"),
        Some(r) => {
            if let Ok(w) = r.parse::<f32>() {
                if w.is_finite() && w >= 0.0 {
                    apply_kv(node, &format!("{prop_prefix}Width"), &format!("{w}px"));
                    if w == 0.0 {
                        apply_kv(node, &format!("{prop_prefix}Style"), "none");
                    }
                }
            } else if matches!(r, "solid" | "dashed" | "dotted" | "none" | "hidden" | "double") {
                apply_kv(node, &format!("{prop_prefix}Style"), r);
            } else if let Some(arb) = r.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                let trimmed = arb.trim();
                if trimmed.starts_with('#')
                    || trimmed.starts_with("rgb")
                    || trimmed.starts_with("hsl")
                    || trimmed.starts_with("oklch")
                    || trimmed.starts_with("var(")
                {
                    apply_kv(node, &format!("{prop_prefix}Color"), trimmed);
                } else {
                    apply_kv(node, &format!("{prop_prefix}Width"), trimmed);
                }
            }
        }
    }
}

struct PreExistingTailwindFields {
    pad_start: bool,
    pad_end: bool,
    pad_left: bool,
    pad_right: bool,
    mar_start: bool,
    mar_end: bool,
    mar_left: bool,
    mar_right: bool,
    ins_start: bool,
    ins_end: bool,
    ins_left: bool,
    ins_right: bool,
    rad_top_start: bool,
    rad_top_end: bool,
    rad_bottom_start: bool,
    rad_bottom_end: bool,
    rad_top_left: bool,
    rad_top_right: bool,
    rad_bottom_left: bool,
    rad_bottom_right: bool,
    border_start: bool,
    border_end: bool,
    border_left: bool,
    border_right: bool,
    text_align: bool,
}

impl PreExistingTailwindFields {
    fn capture(node: &UINodeMut<'_>) -> Self {
        let ls = node.layout_style();
        let pad = ls.padding();
        let mar = ls.margin();
        let ins = ls.inset();
        let rad = ls.radius();
        let bs = ls.border_sides();
        Self {
            pad_start: pad.has_start(),
            pad_end: pad.has_end(),
            pad_left: pad.has_left(),
            pad_right: pad.has_right(),
            mar_start: mar.has_start(),
            mar_end: mar.has_end(),
            mar_left: mar.has_left(),
            mar_right: mar.has_right(),
            ins_start: ins.has_start(),
            ins_end: ins.has_end(),
            ins_left: ins.has_left(),
            ins_right: ins.has_right(),
            rad_top_start: rad.has_top_start(),
            rad_top_end: rad.has_top_end(),
            rad_bottom_start: rad.has_bottom_start(),
            rad_bottom_end: rad.has_bottom_end(),
            rad_top_left: rad.has_top_left(),
            rad_top_right: rad.has_top_right(),
            rad_bottom_left: rad.has_bottom_left(),
            rad_bottom_right: rad.has_bottom_right(),
            border_start: bs.has_start(),
            border_end: bs.has_end(),
            border_left: bs.has_left(),
            border_right: bs.has_right(),
            text_align: !ls.text_style().text_align().is_unset(),
        }
    }

    fn has_style_key(&self, key: &str) -> bool {
        match key {
            "paddingInlineStart" => self.pad_start,
            "paddingInlineEnd" => self.pad_end,
            "paddingLeft" => self.pad_left,
            "paddingRight" => self.pad_right,
            "marginInlineStart" => self.mar_start,
            "marginInlineEnd" => self.mar_end,
            "marginLeft" => self.mar_left,
            "marginRight" => self.mar_right,
            "insetInlineStart" => self.ins_start,
            "insetInlineEnd" => self.ins_end,
            "left" => self.ins_left,
            "right" => self.ins_right,
            "borderStartStartRadius" => self.rad_top_start,
            "borderStartEndRadius" => self.rad_top_end,
            "borderEndStartRadius" => self.rad_bottom_start,
            "borderEndEndRadius" => self.rad_bottom_end,
            "borderTopLeftRadius" => self.rad_top_left,
            "borderTopRightRadius" => self.rad_top_right,
            "borderBottomLeftRadius" => self.rad_bottom_left,
            "borderBottomRightRadius" => self.rad_bottom_right,
            "borderInlineStart" => self.border_start,
            "borderInlineEnd" => self.border_end,
            "borderLeft" => self.border_left,
            "borderRight" => self.border_right,
            _ => false,
        }
    }
}

fn apply_tailwind_class(node: &mut UINodeMut<'_>, c: &str, pre: &PreExistingTailwindFields) {
    if c == "rtl:-scale-x-100" {
        node.set_mirror_in_rtl(true);
        return;
    }
    match c {
        "text-start" => {
            if !pre.text_align {
                node.layout_style_mut()
                    .text_style_mut()
                    .set_text_align(layout_rust_proto::CssTextAlign::Start);
            }
            return;
        }
        "text-end" => {
            if !pre.text_align {
                node.layout_style_mut()
                    .text_style_mut()
                    .set_text_align(layout_rust_proto::CssTextAlign::End);
            }
            return;
        }
        "text-left" => {
            if !pre.text_align {
                node.layout_style_mut()
                    .text_style_mut()
                    .set_text_align(layout_rust_proto::CssTextAlign::Left);
            }
            return;
        }
        "text-right" => {
            if !pre.text_align {
                node.layout_style_mut()
                    .text_style_mut()
                    .set_text_align(layout_rust_proto::CssTextAlign::Right);
            }
            return;
        }
        _ => {}
    }

    let apply_kv = |node: &mut UINodeMut<'_>, k: &str, v: &str| {
        aether_style_kv::apply_layout_style_kv(
            node.layout_style_mut(),
            k,
            v,
            aether_style_kv::UntypedPolicy::Drop,
        );
    };

    // Spacing: padding (`ps-*`, `pe-*`, `pl-*`, `pr-*`), margin (`ms-*`, `me-*`,
    // `ml-*`, `mr-*`, plus negative `-ms-*` etc.), and inset (`start-*`,
    // `end-*`, `left-*`, `right-*`, plus negative `-start-*` etc.).
    let (neg, body) = match c.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, c),
    };
    for (prefix, style_key, allow_neg) in [
        ("ps-", "paddingInlineStart", false),
        ("pe-", "paddingInlineEnd", false),
        ("pl-", "paddingLeft", false),
        ("pr-", "paddingRight", false),
        ("ms-", "marginInlineStart", true),
        ("me-", "marginInlineEnd", true),
        ("ml-", "marginLeft", true),
        ("mr-", "marginRight", true),
        ("start-", "insetInlineStart", true),
        ("end-", "insetInlineEnd", true),
        ("left-", "left", true),
        ("right-", "right", true),
    ] {
        if neg && !allow_neg {
            continue;
        }
        if let Some(suffix) = body.strip_prefix(prefix) {
            if let Some(css_len) = parse_tailwind_spacing_css(suffix, neg) {
                if !pre.has_style_key(style_key) {
                    apply_kv(node, style_key, &css_len);
                }
                return;
            }
        }
    }
    if neg {
        return;
    }

    // Border sides (`border-s`, `border-s-*`, `border-e`, `border-e-*`,
    // `border-l`, `border-l-*`, `border-r`, `border-r-*`).
    for (bare, prefix, prop_prefix) in [
        ("border-s", "border-s-", "borderInlineStart"),
        ("border-e", "border-e-", "borderInlineEnd"),
        ("border-l", "border-l-", "borderLeft"),
        ("border-r", "border-r-", "borderRight"),
    ] {
        if c == bare {
            if !pre.has_style_key(prop_prefix) {
                apply_tailwind_border_side(node, prop_prefix, None);
            }
            return;
        }
        if let Some(rest) = c.strip_prefix(prefix) {
            if !pre.has_style_key(prop_prefix) {
                apply_tailwind_border_side(node, prop_prefix, Some(rest));
            }
            return;
        }
    }

    // Corner radii (`rounded-ss*`, `rounded-se*`, `rounded-es*`, `rounded-ee*`,
    // `rounded-s*`, `rounded-e*`, `rounded-tl*`, `rounded-tr*`, `rounded-bl*`,
    // `rounded-br*`, `rounded-l*`, `rounded-r*`).
    let radius_rules: &[(&str, &str, &[&str])] = &[
        ("rounded-ss", "rounded-ss-", &["borderStartStartRadius"]),
        ("rounded-se", "rounded-se-", &["borderStartEndRadius"]),
        ("rounded-es", "rounded-es-", &["borderEndStartRadius"]),
        ("rounded-ee", "rounded-ee-", &["borderEndEndRadius"]),
        ("rounded-s", "rounded-s-", &["borderStartStartRadius", "borderEndStartRadius"]),
        ("rounded-e", "rounded-e-", &["borderStartEndRadius", "borderEndEndRadius"]),
        ("rounded-tl", "rounded-tl-", &["borderTopLeftRadius"]),
        ("rounded-tr", "rounded-tr-", &["borderTopRightRadius"]),
        ("rounded-bl", "rounded-bl-", &["borderBottomLeftRadius"]),
        ("rounded-br", "rounded-br-", &["borderBottomRightRadius"]),
        ("rounded-l", "rounded-l-", &["borderTopLeftRadius", "borderBottomLeftRadius"]),
        ("rounded-r", "rounded-r-", &["borderTopRightRadius", "borderBottomRightRadius"]),
    ];
    for (bare, prefix, keys) in radius_rules {
        if c == *bare {
            if let Some(css_len) = parse_tailwind_radius_css(None) {
                for k in *keys {
                    if !pre.has_style_key(k) {
                        apply_kv(node, k, &css_len);
                    }
                }
                return;
            }
        } else if let Some(rest) = c.strip_prefix(prefix) {
            if let Some(css_len) = parse_tailwind_radius_css(Some(rest)) {
                for k in *keys {
                    if !pre.has_style_key(k) {
                        apply_kv(node, k, &css_len);
                    }
                }
                return;
            }
        }
    }
}

/// `className`: every class is a selector; the four Tailwind animation
/// classes also configure the built-in animation when nothing else has,
/// directional Tailwind utilities (`rtl:-scale-x-100`, `ps-*`, `pe-*`, `ms-*`,
/// `me-*`, `start-*`, `end-*`, `border-s*`, `rounded-s*`, etc.) populate the
/// typed layout fields, and `h1`..`h6` set the accessibility heading level.
fn class_names(node: &mut UINodeMut<'_>, value: &str) {
    let pre = PreExistingTailwindFields::capture(node);
    for c in value.split_whitespace() {
        node.class_selectors_mut().push(c);
        if matches!(c, "animate-pulse" | "animate-spin" | "animate-ping" | "animate-bounce")
            && !node.has_animation()
        {
            if let Some(cfg) = crate::aether_web_ssr::create_builtin_animation_config(c) {
                node.set_animation(cfg);
            }
        }
        apply_tailwind_class(node, c, &pre);
        let heading = match c {
            "h1" => 1,
            "h2" => 2,
            "h3" => 3,
            "h4" => 4,
            "h5" => 5,
            "h6" => 6,
            _ => continue,
        };
        node.set_a11y_heading_level(heading);
    }
}

/// `placeholder`: an input's hint text; an image's placeholder, where the
/// word `none` is presence with an empty value -- how "the author asked for
/// no placeholder" is distinguished from "the author said nothing", which
/// the image pass relies on.
fn placeholder(node: &mut UINodeMut<'_>, value: &str) {
    if node.r#type() == NodeType::Image {
        if value == "none" {
            node.set_image_placeholder("");
        } else {
            node.set_image_placeholder(value);
        }
    } else {
        node.set_input_placeholder(value);
    }
}

/// `tabIndex`: typed when it is a whole number; the web reads anything else
/// as written.
fn tab_index(node: &mut UINodeMut<'_>, value: &str) {
    match value.parse::<i32>() {
        Ok(idx) => node.set_tab_index(idx),
        Err(_) => passthrough_string(node, "tabIndex", value),
    }
}

fn validation_rule(node: &mut UINodeMut<'_>, rule_type: &str, message: &str) {
    let mut rule = layout_rust_proto::ValidationRule::new();
    rule.set_rule_type(rule_type);
    if !message.is_empty() {
        rule.set_error_message(message);
    }
    node.validation_rules_mut().push(rule);
}

/// `required`: a truth token turns the rule on or off; any other string is
/// the author's own message. The title is applied afterwards by
/// `finish_validation_rules`, so `required title="Name"` and `title="Name"
/// required` compile alike.
fn required(node: &mut UINodeMut<'_>, value: &str) {
    let message = match attr_bool_token(value) {
        Some(true) => "",
        // `required="false"` / `required={false}`: no rule at all.
        Some(false) => return,
        None => value,
    };
    validation_rule(node, "required", message);
}

/// `pattern`: the rule adopts the title as its message, when there is one,
/// in `finish_validation_rules`, whatever the attribute order.
fn pattern(node: &mut UINodeMut<'_>, value: &str) {
    let mut rule = layout_rust_proto::ValidationRule::new();
    rule.set_rule_type("pattern");
    rule.set_pattern(value);
    node.validation_rules_mut().push(rule);
}

/// `min` / `max`: a typed bound (a number, or an ISO-8601 date or time as
/// written), and a validation rule when it is a number.
fn value_bound_rule(
    node: &mut UINodeMut<'_>,
    value: &str,
    set_bound: fn(&mut UINodeMut<'_>, ValueBound),
    rule_type: &str,
) {
    set_bound(node, value_bound(value));
    if value.parse::<f64>().is_ok() {
        validation_rule(node, rule_type, "");
    }
}

/// `visibleKey` names the state key a dialog or a drawer reads its openness
/// from; `modal` is the same word for both, on different fields.
fn visible_key(node: &mut UINodeMut<'_>, value: &str) {
    if node.r#type() == NodeType::Drawer {
        node.set_drawer_visible_key(value);
    } else {
        node.set_dialog_visible_key(value);
    }
}

fn modal(node: &mut UINodeMut<'_>, is_modal: bool) {
    node.set_a11y_modal(is_modal);
    if node.r#type() == NodeType::Drawer {
        node.set_drawer_modal(is_modal);
    } else {
        node.set_dialog_modal(is_modal);
    }
}

fn svg_fill(node: &mut UINodeMut<'_>, value: &str) {
    node.svg_element_mut().fill_mut().const_expr_mut().set_string_value(value);
}

fn svg_stroke(node: &mut UINodeMut<'_>, value: &str) {
    node.svg_element_mut().stroke_mut().const_expr_mut().set_string_value(value);
}

fn decode_base64_strict(input: &str) -> Option<Vec<u8>> {
    let bytes = input.trim().as_bytes();
    if bytes.is_empty() || bytes.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for chunk in bytes.chunks_exact(4) {
        let mut vals = [0u8; 4];
        let mut pad = 0usize;
        for (i, &b) in chunk.iter().enumerate() {
            if b == b'=' {
                if i < 2 || (i == 2 && chunk[3] != b'=') {
                    return None;
                }
                pad += 1;
                vals[i] = 0;
            } else {
                if pad > 0 {
                    return None;
                }
                vals[i] = match b {
                    b'A'..=b'Z' => b - b'A',
                    b'a'..=b'z' => b - b'a' + 26,
                    b'0'..=b'9' => b - b'0' + 52,
                    b'+' | b'-' => 62,
                    b'/' | b'_' => 63,
                    _ => return None,
                };
            }
        }
        let triple = ((vals[0] as u32) << 18)
            | ((vals[1] as u32) << 12)
            | ((vals[2] as u32) << 6)
            | (vals[3] as u32);
        out.push(((triple >> 16) & 0xFF) as u8);
        if pad < 2 {
            out.push(((triple >> 8) & 0xFF) as u8);
        }
        if pad < 1 {
            out.push((triple & 0xFF) as u8);
        }
    }
    Some(out)
}

fn logging_payload(node: &mut UINodeMut<'_>, value: &str) {
    if value.is_empty() {
        return;
    }
    if let Some(rest) = value.strip_prefix("base64:") {
        if let Some(decoded) = decode_base64_strict(rest) {
            node.set_logging_payload(&decoded);
            return;
        }
    } else if let Some(rest) = value.strip_prefix("raw:") {
        node.set_logging_payload(rest.as_bytes());
        return;
    } else if let Some(decoded) = decode_base64_strict(value) {
        node.set_logging_payload(&decoded);
        return;
    }
    node.set_logging_payload(value.as_bytes());
}

// ---------------------------------------------------------------------------
// The table. One row per spelling, in byte order (`table_is_in_byte_order`
// pins it); a spelling an ecosystem uses is a row, a spelling nobody uses is
// not -- `trackingId` is the JSX name, `data-track-id` what the SSR emits,
// `data-ve-id` what server-rendered Google pages carry. The React Native and
// lower-case HTML spellings that `apply_attribute`'s alias map folds
// (`testID`, `readOnly`, `autoFocus`, `srcSet`, ...) never reach the table
// under their own names.
// ---------------------------------------------------------------------------

#[rustfmt::skip]
pub(super) static ATTRS: &[(&str, Set)] = &[
    ("a11y-is-container", Bool(|n, b| n.set_a11y_is_container(b))),
    ("a11yExpanded", Bool(|n, b| n.set_a11y_expanded(b))),
    ("a11yHeadingLevel", Int(|n, level| n.set_a11y_heading_level(level))),
    // aria-hidden: off the accessibility tree, still on screen. Not HTML
    // `hidden` (below), which is not rendered at all; layout.proto carries
    // them as two fields (118 vs 146) and neither row writes the other.
    ("a11yHidden", Bool(|n, b| n.set_a11y_hidden(b))),
    ("a11yHint", Text(|n, v| n.set_a11y_hint(v))),
    ("a11yIsContainer", Bool(|n, b| n.set_a11y_is_container(b))),
    ("a11yLabel", Text(|n, v| n.set_a11y_label(v))),
    ("a11yLive", Enum(&A11Y_LIVE)),
    ("a11yRole", Text(|n, v| n.set_a11y_role(v))),
    ("abbr", Text(|n, v| n.table_cell_mut().set_abbreviation(v))),
    // Split once, here, so that no client has to.
    ("accept", Text(|n, v| {
        for media_type in v.split(',') {
            let trimmed = media_type.trim();
            if !trimmed.is_empty() {
                n.accepted_media_types_mut().push(trimmed);
            }
        }
    })),
    ("action", Custom(|cx, n, a| cx.form_passthrough(n, a))),
    // A decorative image: empty alternative text, not the word "true".
    ("alt", BareText { bare: "", set: |n, v| n.set_image_alt(v) }),
    ("anchor", Custom(|cx, n, a| cx.drawer_edge(n, a))),
    ("animation", Text(|n, v| {
        if let Some(config) = crate::aether_web_ssr::parse_animation_shorthand(v, None) {
            n.set_animation(config);
        }
    })),
    ("aria-busy", Bool(|n, b| n.set_a11y_busy(b))),
    ("aria-checked", Bool(|n, b| n.set_a11y_checked(b))),
    ("aria-controls", Text(|n, v| n.set_a11y_controls(v))),
    ("aria-current", Text(|n, v| n.set_a11y_current(v))),
    ("aria-disabled", Bool(|n, b| n.set_a11y_disabled(b))),
    ("aria-invalid", Bool(|n, b| n.set_a11y_invalid(b))),
    ("aria-labelledby", Text(|n, v| n.set_a11y_labelled_by(v))),
    ("aria-modal", Bool(modal)),
    ("aria-pressed", Bool(|n, b| n.set_a11y_pressed(b))),
    ("aria-readonly", Bool(|n, b| n.set_a11y_readonly(b))),
    ("aria-required", Bool(|n, b| n.set_a11y_required(b))),
    ("aria-selected", Bool(|n, b| n.set_a11y_selected(b))),
    ("aria-valuemax", Number(|n, v| n.set_a11y_value_max(v))),
    ("aria-valuemin", Number(|n, v| n.set_a11y_value_min(v))),
    ("aria-valuenow", Number(|n, v| n.set_a11y_value_now(v))),
    ("aria-valuetext", Text(|n, v| n.set_a11y_value_text(v))),
    ("ariaBusy", Bool(|n, b| n.set_a11y_busy(b))),
    ("ariaChecked", Bool(|n, b| n.set_a11y_checked(b))),
    ("ariaControls", Text(|n, v| n.set_a11y_controls(v))),
    ("ariaCurrent", Text(|n, v| n.set_a11y_current(v))),
    ("ariaDisabled", Bool(|n, b| n.set_a11y_disabled(b))),
    ("ariaInvalid", Bool(|n, b| n.set_a11y_invalid(b))),
    ("ariaLabelledBy", Text(|n, v| n.set_a11y_labelled_by(v))),
    ("ariaModal", Bool(modal)),
    ("ariaPressed", Bool(|n, b| n.set_a11y_pressed(b))),
    ("ariaReadOnly", Bool(|n, b| n.set_a11y_readonly(b))),
    ("ariaRequired", Bool(|n, b| n.set_a11y_required(b))),
    ("ariaSelected", Bool(|n, b| n.set_a11y_selected(b))),
    ("ariaValueMax", Number(|n, v| n.set_a11y_value_max(v))),
    ("ariaValueMin", Number(|n, v| n.set_a11y_value_min(v))),
    ("ariaValueNow", Number(|n, v| n.set_a11y_value_now(v))),
    ("ariaValueText", Text(|n, v| n.set_a11y_value_text(v))),
    ("autoCapitalize", Enum(&AUTO_CAPITALIZE)),
    ("autoComplete", Text(|n, v| n.set_autofill_hint(v))),
    // Enumerated on/off in HTML, boolean in React Native: "off" is the one
    // extra veto.
    ("autoCorrect", Text(|n, v| n.set_auto_correct(v != "off" && attr_bool(v)))),
    // A dialog or bottom sheet closes itself this long after it opens.
    ("autoDismissMs", Number(|n, ms| n.set_dialog_auto_dismiss_ms(ms.max(0.0).round() as u32))),
    ("autocapitalize", Enum(&AUTO_CAPITALIZE)),
    ("autocorrect", Text(|n, v| n.set_auto_correct(v != "off" && attr_bool(v)))),
    (PROP_AUTOFOCUS, Bool(|n, b| n.set_auto_focus(b))),
    ("autoplay", Bool(|n, b| n.set_media_auto_play(b))),
    ("backdropBlur", Int(|n, blur| n.set_dialog_backdrop_blur(blur))),
    (
        "backgroundInteractionUpTo",
        Int(|n, idx| n.set_dialog_sheet_background_interaction_up_to(idx)),
    ),
    ("blurDataURL", Text(|n, v| n.set_image_placeholder(v))),
    ("checked", Bool(|n, b| n.set_checked(b))),
    ("cite", Text(|n, v| n.set_cite_url(v))),
    ("className", Text(class_names)),
    ("cols", Int(|n, count| n.set_visible_column_count(count))),
    ("colspan", Custom(|cx, n, a| cx.table_cell_span(n, a))),
    ("contentEditable", Text(|n, v| n.set_content_editable(v))),
    ("contenteditable", Text(|n, v| n.set_content_editable(v))),
    ("controls", Bool(|n, b| n.set_media_controls_visible(b))),
    ("crossorigin", Enum(&CROSSORIGIN)),
    ("data-logging-payload", Text(logging_payload)),
    // The Testing Library convention; the React Native spellings (`testID`,
    // `testId`, `data-test`) are folded onto it by the alias map.
    ("data-testid", Text(|n, v| n.set_test_id(v))),
    ("data-track-desc", Text(|n, v| n.set_tracking_description(v))),
    ("data-track-id", Text(|n, v| n.set_tracking_id(v))),
    ("data-track-type", Text(|n, v| n.set_tracking_type(v))),
    ("data-ve-id", Text(|n, v| n.set_tracking_id(v))),
    ("data-ve-type", Text(|n, v| n.set_tracking_type(v))),
    ("data-ved", Text(|n, v| n.set_tracking_description(v))),
    ("datalistId", Text(|n, v| n.set_datalist_id(v))),
    ("dateTime", Text(|n, v| n.set_date_time(v))),
    ("detentKey", Text(|n, v| n.set_dialog_sheet_detent_key(v))),
    ("dialogVisibleKey", Text(visible_key)),
    ("dir", Enum(&DIR)),
    ("direction", Custom(|cx, n, a| cx.drawer_edge(n, a))),
    ("disabled", Bool(|n, b| n.set_disabled(b))),
    ("dismissible", Bool(|n, b| n.set_dialog_dismissible(b))),
    // A bare `download` asks for a download and lets the server name the
    // file; the empty string marks presence, which is what distinguishes it
    // from an absent attribute -- and is what React renders for
    // `download={true}`.
    ("download", BareText { bare: "", set: |n, v| n.set_download_filename(v) }),
    ("dragAxis", Custom(|cx, n, a| {
        cx.walk.element_drag_axis_mask |= 0x08;
        let axis = match a.value.trim().to_ascii_lowercase().as_str() {
            "horizontal" | "x" => layout_rust_proto::DragAxis::Horizontal,
            "vertical" | "y" => layout_rust_proto::DragAxis::Vertical,
            _ => layout_rust_proto::DragAxis::Unspecified,
        };
        n.gesture_mut().set_drag_axis(axis);
    })),
    ("dragIndicator", Bool(|n, b| n.set_dialog_sheet_drag_indicator(b))),
    ("dragXKey", Text(|n, v| n.gesture_mut().set_drag_x_key(v))),
    ("dragYKey", Text(|n, v| n.gesture_mut().set_drag_y_key(v))),
    ("drag_x_key", Text(|n, v| n.gesture_mut().set_drag_x_key(v))),
    ("drag_y_key", Text(|n, v| n.gesture_mut().set_drag_y_key(v))),
    // Enumerated true/false/auto; "auto" is the browser default, which for
    // everything but images and links means not draggable.
    ("draggable", Text(|n, v| n.set_draggable(v != "auto" && attr_bool(v)))),
    ("drawerVisibleKey", Text(visible_key)),
    ("edge", Custom(|cx, n, a| cx.drawer_edge(n, a))),
    ("encType", Enum(&FORM_ENC_TYPE)),
    ("endReachedThreshold", Number32(|n, t| n.set_scroll_end_reached_threshold(t))),
    ("enterKeyHint", Enum(&ENTER_KEY_HINT)),
    ("enterkeyhint", Enum(&ENTER_KEY_HINT)),
    ("facing", Enum(&FACING)),
    ("fetchpriority", Enum(&FETCHPRIORITY)),
    // An SVG shape's paint; on an <Icon>, which variant of the glyph is drawn.
    ("fill", Custom(|cx, n, a| {
        if n.r#type() == NodeType::Icon {
            cx.icon_fill_attribute(n, a);
        } else {
            svg_fill(n, a.value);
        }
    })),
    ("filled", Custom(|cx, n, a| cx.icon_filled_attribute(n, a))),
    ("for", Text(|n, v| n.set_labels_node_id(v))),
    // The id of the owning form, which lets a control live outside the
    // <form> element it submits with.
    ("form", Text(|n, v| n.set_form_id(v))),
    ("formAction", Custom(|cx, n, a| cx.form_passthrough(n, a))),
    ("formEncType", Enum(&FORM_ENC_TYPE)),
    ("formMethod", Custom(|cx, n, a| cx.form_passthrough(n, a))),
    ("formNoValidate", Custom(|cx, n, a| cx.no_validate_passthrough(n, a))),
    ("formTarget", Custom(|cx, n, a| cx.form_passthrough(n, a))),
    // `formenctype` has no alias in the alias map, so both spellings are rows.
    ("formenctype", Enum(&FORM_ENC_TYPE)),
    ("fullResUrl", Text(|n, v| n.set_image_full_res_url(v))),
    ("gallery", Text(|n, v| n.set_image_gallery(v))),
    ("headers", Text(|n, v| {
        for id in v.split_whitespace() {
            n.table_cell_mut().header_ids_mut().push(id);
        }
    })),
    ("height", Text(|n, v| dimension(n, v, |n, v| { let mut ls = n.layout_style_mut(); aether_style_kv::write_dimension_value(v, || ls.height_mut()); }, |n, px| n.set_image_height(px)))),
    // HTML `hidden`: not rendered, takes no space. Typed rather than
    // html_passthrough, which Android and iOS never read, so it takes effect
    // on mobile.
    (ATTR_STD_HIDDEN, Bool(|n, b| n.set_hidden(b))),
    ("high", Number(|n, v| n.meter_thresholds_mut().set_high(v))),
    ("href", Custom(|cx, n, a| cx.url_attribute(n, a))),
    ("id", Custom(|cx, n, a| cx.id_attribute(n, a))),
    // HTML `inert`: the subtree still renders but cannot be focused or
    // interacted with, and leaves the accessibility tree. Typed for the same
    // reason as `hidden`.
    (PROP_INERT, Bool(|n, b| n.set_inert(b))),
    ("infiniteAnimation", Text(infinite_animation)),
    ("inputMode", Enum(&INPUT_MODE)),
    ("inputStateKey", Text(|n, v| n.set_input_state_key(v))),
    ("inputmode", Enum(&INPUT_MODE)),
    ("isLoadingKey", Text(|n, v| n.set_scroll_is_loading_key(v))),
    ("isSelected", Bool(|n, b| n.set_is_selected(b))),
    ("itemHeight", Number(|n, h| n.set_scroll_item_height(h.round() as i32))),
    ("label", Text(|n, v| n.set_label(v))),
    ("lang", Text(|n, v| {
        if let Some(canonical) = aether_common::locale_direction::canonicalize_tag(v) {
            n.set_language_tag(&canonical);
        } else {
            n.set_language_tag(v);
        }
    })),
    ("lazyTargetUrl", Custom(|cx, n, a| cx.lazy_target_url_attribute(n, a))),
    ("list", Text(|n, v| n.set_datalist_id(v))),
    ("loading", Enum(&LOADING)),
    ("loggingPayload", Text(logging_payload)),
    ("loop", Bool(|n, b| n.set_media_loop(b))),
    // <meter low|high|optimum>: typed in `meter_thresholds` so the gauge
    // bands reach Android and iOS. The fields are `optional` so a legitimate
    // 0.0 stays distinguishable from "the author omitted it".
    ("low", Number(|n, v| n.meter_thresholds_mut().set_low(v))),
    ("max", Text(|n, v| value_bound_rule(n, v, |n, b| n.set_max_value(b), "max"))),
    ("maxlength", Int(|n, len| {
        n.set_max_length(len);
        validation_rule(n, "maxlength", "");
    })),
    ("method", Custom(|cx, n, a| cx.form_passthrough(n, a))),
    ("min", Text(|n, v| value_bound_rule(n, v, |n, b| n.set_min_value(b), "min"))),
    ("minDistance", Number32(|n, d| n.set_slider_min_distance(d.max(0.0)))),
    ("minlength", Int(|n, len| {
        n.set_min_length(len);
        validation_rule(n, "minlength", "");
    })),
    ("mirrorInRtl", Bool(|n, b| n.set_mirror_in_rtl(b))),
    ("modal", Bool(modal)),
    ("multiline", Bool(|n, b| n.set_input_multiline(b))),
    ("multiple", Bool(|n, b| n.set_allows_multiple_selection(b))),
    ("muted", Bool(|n, b| n.set_media_muted(b))),
    // <input name> / <select name>: the field's key inside its form. Typed so
    // both mobile clients see it and a mobile form can name its own fields.
    // On <Icon name="...">, also populates text_value and component_props["name"].
    ("name", Text(|n, v| {
        n.set_form_field_name(v);
        if n.r#type() == NodeType::Icon {
            n.set_text_value(v);
            let mut lv = LiteralValue::new();
            lv.set_string_value(v);
            n.component_props_mut().insert("name", lv);
        }
    })),
    ("noValidate", Custom(|cx, n, a| cx.no_validate_passthrough(n, a))),
    ("nodeTitle", Text(|n, v| {
        n.set_node_title(v);
        n.set_a11y_hint(v);
    })),
    ("object-fit", Text(|n, v| n.set_media_object_fit(v))),
    ("objectFit", Text(|n, v| n.set_media_object_fit(v))),
    // <details open>: an HTML boolean attribute, typed so mobile reads it.
    // Only <details> takes this row -- <dialog> openness travels on
    // `visible` / `modal`, and the StateBinding keyed "open" is emitted by
    // that `visible` path in `apply_attribute`, not here.
    ("open", Bool(|n, b| n.set_details_open(b))),
    ("optimum", Number(|n, v| n.meter_thresholds_mut().set_optimum(v))),
    ("orientation", Custom(|cx, n, a| cx.divider_orientation_attribute(n, a))),
    ("overscan", Number(|n, count| n.set_scroll_overscan_count(count.round() as i32))),
    ("pattern", Text(pattern)),
    // A bottom sheet's initial height as a fraction of the window, (0, 1].
    ("peekFraction", Number32(|n, f| n.set_dialog_sheet_peek_fraction(f.clamp(0.0, 1.0)))),
    ("placeholder", Text(placeholder)),
    ("placement", Custom(|cx, n, a| cx.drawer_edge(n, a))),
    ("playbackRate", Number(|n, v| n.set_media_playback_rate(v as f32))),
    ("playsinline", Bool(|n, b| n.set_plays_inline(b))),
    // A bare `popover` is HTML's `auto` state.
    ("popover", BareText { bare: "auto", set: |n, v| n.set_popover_mode(v) }),
    ("popoverTarget", Text(|n, v| n.set_popover_target_id(v))),
    ("popoverTargetAction", Text(|n, v| n.set_popover_target_action(v))),
    ("popovertarget", Text(|n, v| n.set_popover_target_id(v))),
    ("popovertargetaction", Text(|n, v| n.set_popover_target_action(v))),
    ("poster", Text(|n, v| n.set_media_poster(v))),
    (PROP_PREFETCH, Enum(&PREFETCH)),
    ("preload", Enum(&PRELOAD)),
    ("priority", Bool(|n, b| n.set_image_priority(b))),
    ("rangeEndKey", Text(|n, v| n.set_slider_range_end_key(v))),
    ("readonly", Bool(|n, b| n.set_read_only(b))),
    ("referrerpolicy", Enum(&REFERRERPOLICY)),
    ("refreshing", Bool(|n, b| n.set_scroll_refreshing(b))),
    ("rel", Text(|n, v| n.set_link_relations(v))),
    (PROP_REPLACE, Bool(|n, b| n.set_replaces_history_entry(b))),
    ("required", Text(required)),
    // <ol reversed>: an HTML boolean attribute, so a valueless `reversed`
    // and `reversed=""` are both true; only an explicit "false" is false.
    ("reversed", Bool(|n, b| n.list_marker_mut().set_reversed(b))),
    ("rows", Int(|n, count| n.set_visible_line_count(count))),
    ("rowspan", Custom(|cx, n, a| cx.table_cell_span(n, a))),
    ("sandbox", Custom(|cx, n, a| cx.apply_sandbox_attribute(n, a.value, a.span_start))),
    ("scope", Custom(|cx, n, a| cx.table_header_scope(n, a))),
    // A dialog or bottom sheet's scrim opacity, [0, 1].
    ("scrimOpacity", Number32(|n, o| n.set_dialog_scrim_opacity(o.clamp(0.0, 1.0)))),
    ("scrollIndicatorVisible", Bool(|n, b| n.set_scroll_indicator_visible(b))),
    // Scroll-linked state (STATE_SEMANTICS.md §13), written once per frame by the scroll view.
    ("scrollOffsetKey", Text(|n, v| n.set_scroll_offset_key(v))),
    ("scrollProgressKey", Text(|n, v| n.set_scroll_progress_key(v))),
    ("selected", Bool(|n, b| n.set_is_selected(b))),
    ("sharedElement", Text(|n, v| n.set_shared_element_tag(v))),
    ("side", Custom(|cx, n, a| cx.drawer_edge(n, a))),
    ("size", Enum(&SIZE)),
    ("sizes", Text(|n, v| n.set_image_sizes(v))),
    ("spellCheck", Bool(|n, b| n.set_spell_check(b))),
    ("spellcheck", Bool(|n, b| n.set_spell_check(b))),
    ("src", Custom(|cx, n, a| cx.url_attribute(n, a))),
    ("srcdoc", Text(|n, v| n.set_html_source(v))),
    ("srcset", Text(|n, v| n.set_image_srcset(v))),
    // <ol start="N">: typed so mobile sees it. The field is `optional` so an
    // explicit `start="0"` stays distinguishable from an absent attribute,
    // whose meaning is 1.
    ("start", Int(|n, from| n.list_marker_mut().set_start(from))),
    ("stateKey", Text(|n, v| n.set_input_state_key(v))),
    // A number, or the word `any`: two kinds, so a method.
    ("step", Custom(|cx, n, a| cx.step_attribute(n, a))),
    ("stroke", Text(svg_stroke)),
    ("sync-trigger", Enum(&SYNC_TRIGGER)),
    ("syncDebounce", Number(|n, ms| n.set_input_sync_debounce_ms(ms.round() as i32))),
    ("syncTrigger", Enum(&SYNC_TRIGGER)),
    ("sync_trigger", Enum(&SYNC_TRIGGER)),
    ("tabIndex", Text(tab_index)),
    ("target", Enum(&TARGET)),
    // A screen's `title` never reaches the table (`apply_attribute` takes
    // it); on a node it is the tooltip and the accessibility hint.
    ("title", Text(|n, v| {
        n.set_node_title(v);
        n.set_a11y_hint(v);
    })),
    ("to", Custom(|cx, n, a| cx.url_attribute(n, a))),
    ("trackingDescription", Text(|n, v| n.set_tracking_description(v))),
    ("trackingId", Text(|n, v| n.set_tracking_id(v))),
    ("trackingType", Text(|n, v| n.set_tracking_type(v))),
    ("type", Custom(|cx, n, a| cx.type_attribute(n, a))),
    ("url", Custom(|cx, n, a| cx.url_attribute(n, a))),
    ("value", Custom(|cx, n, a| {
        let component_props = cx.takes_component_props(n.as_view());
        value_attribute(n, a.value, component_props);
    })),
    ("variant", Enum(&VARIANT)),
    ("vertical", Custom(|cx, n, a| cx.divider_vertical_attribute(n, a))),
    ("viewBox", Text(|n, v| n.svg_element_mut().set_view_box(v))),
    ("virtualized", Bool(|n, b| n.set_scroll_virtualized(b))),
    (SPEC_VISIBLE_KEY, Text(visible_key)),
    (SPEC_VISIBLE_KEY_SNAKE, Text(visible_key)),
    ("width", Text(|n, v| dimension(n, v, |n, v| { let mut ls = n.layout_style_mut(); aether_style_kv::write_dimension_value(v, || ls.width_mut()); }, |n, px| n.set_image_width(px)))),
    // Of HTML's three values only "off" turns wrapping off; "soft" and
    // "hard" differ solely in whether inserted line breaks are submitted, a
    // form-encoding detail no client renders.
    ("wrap", Text(|n, v| n.set_soft_wrap(v != "off"))),
    ("zoomable", Bool(|n, b| n.set_image_zoomable(b))),
];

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

//! Atomic style registry (`AtomicStyleRegistry`, `FrozenAtomicRegistry`) and CSS value
//! canonicalization.

use super::*;

/// Compilation mode for atomic style optimization.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompilationMode {
    Development,
    Production,
}

impl Default for CompilationMode {
    fn default() -> Self {
        CompilationMode::Production
    }
}

/// Represents a single decomposed atomic CSS rule.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct AtomicRule {
    pub class_name: String,
    pub property: String,
    pub value: String,
    pub pseudo: Option<String>,
    /// Renders an inline `style={{}}` declaration: it goes in `@layer inline`, above the
    /// app's `*.web.css`, as inline styles beat stylesheets.
    #[serde(default)]
    pub inline: bool,
    /// The media query of an `@media` rule's declaration (`StyleClass.media`): the rule goes
    /// inside `@media <query> { … }`.
    #[serde(default)]
    pub media: Option<String>,
    /// The query's position among the stylesheet's queries: rules of a later query come later,
    /// as later rules do in CSS.
    #[serde(default)]
    pub media_order: u32,
}

/// Build-time mutable registry that accumulates all unique atomic rules across all layouts.
#[derive(Clone, Debug, Default)]
pub struct AtomicStyleRegistry {
    pub rules: HashMap<String, AtomicRule>,
    pub lookup: HashMap<String, String>, // signature -> class_name
    pub mode: CompilationMode,
}

/// Server-side immutable registry for lock-free, zero-mutation layout compilation.
#[derive(Clone, Debug, Default)]
pub struct FrozenAtomicRegistry {
    pub lookup: HashMap<String, String>,
    pub mode: CompilationMode,
    /// The app rules SSR resolves into atomic classes (`crate::atomic`). `None` resolves inline
    /// styles only and keeps every authored class.
    pub web: Option<std::sync::Arc<crate::atomic::WebStyles>>,
    /// Optional compiled `IconBundle` + `sys.icon.*` token overrides for SSR `<symbol>` sprites.
    pub icons: Option<std::sync::Arc<crate::html::icon::WebIconBundle>>,
    /// The atomic classes the global stylesheet defines; a page inlines only the rules it
    /// lacks (`AtomicSink::page_css_excluding`).
    pub global_classes: std::sync::Arc<HashSet<String>>,
}

/// Checks if an attribute name corresponds to a visual style property and returns its CSS property
/// name.
pub fn is_style_attribute(attr: &str) -> Option<&'static str> {
    match attr {
        "padding" => Some("padding"),
        "paddingLeft" | "padding-left" => Some("padding-left"),
        "paddingTop" | "padding-top" => Some("padding-top"),
        "paddingRight" | "padding-right" => Some("padding-right"),
        "paddingBottom" | "padding-bottom" => Some("padding-bottom"),
        "paddingInlineStart" | "padding-inline-start" | "paddingStart" | "padding-start" => {
            Some("padding-inline-start")
        }
        "paddingInlineEnd" | "padding-inline-end" | "paddingEnd" | "padding-end" => {
            Some("padding-inline-end")
        }
        "paddingInline" | "padding-inline" => Some("padding-inline"),
        "paddingBlockStart" | "padding-block-start" => Some("padding-block-start"),
        "paddingBlockEnd" | "padding-block-end" => Some("padding-block-end"),
        "paddingBlock" | "padding-block" => Some("padding-block"),
        "margin" => Some("margin"),
        "marginLeft" | "margin-left" => Some("margin-left"),
        "marginTop" | "margin-top" => Some("margin-top"),
        "marginRight" | "margin-right" => Some("margin-right"),
        "marginBottom" | "margin-bottom" => Some("margin-bottom"),
        "marginInlineStart" | "margin-inline-start" | "marginStart" | "margin-start" => {
            Some("margin-inline-start")
        }
        "marginInlineEnd" | "margin-inline-end" | "marginEnd" | "margin-end" => {
            Some("margin-inline-end")
        }
        "marginInline" | "margin-inline" => Some("margin-inline"),
        "marginBlockStart" | "margin-block-start" => Some("margin-block-start"),
        "marginBlockEnd" | "margin-block-end" => Some("margin-block-end"),
        "marginBlock" | "margin-block" => Some("margin-block"),
        "border" => Some("border"),
        "borderColor" | "border-color" => Some("border-color"),
        "borderWidth" | "border-width" => Some("border-width"),
        "borderTop" | "border-top" => Some("border-top"),
        "borderBottom" | "border-bottom" => Some("border-bottom"),
        "borderLeft" | "border-left" => Some("border-left"),
        "borderRight" | "border-right" => Some("border-right"),
        "borderInlineStart" | "border-inline-start" | "borderStart" | "border-start" => {
            Some("border-inline-start")
        }
        "borderInlineEnd" | "border-inline-end" | "borderEnd" | "border-end" => {
            Some("border-inline-end")
        }
        "borderInline" | "border-inline" => Some("border-inline"),
        "borderInlineWidth" | "border-inline-width" => Some("border-inline-width"),
        "borderInlineStartWidth" | "border-inline-start-width" => Some("border-inline-start-width"),
        "borderInlineEndWidth" | "border-inline-end-width" => Some("border-inline-end-width"),
        "borderInlineStyle" | "border-inline-style" => Some("border-inline-style"),
        "borderInlineColor" | "border-inline-color" => Some("border-inline-color"),
        "borderTopColor" | "border-top-color" => Some("border-top-color"),
        "borderBottomColor" | "border-bottom-color" => Some("border-bottom-color"),
        "borderLeftColor" | "border-left-color" => Some("border-left-color"),
        "borderRightColor" | "border-right-color" => Some("border-right-color"),
        "borderTopWidth" | "border-top-width" => Some("border-top-width"),
        "borderBottomWidth" | "border-bottom-width" => Some("border-bottom-width"),
        "borderLeftWidth" | "border-left-width" => Some("border-left-width"),
        "borderRightWidth" | "border-right-width" => Some("border-right-width"),
        "borderRadius" | "border-radius" | "cornerRadius" => Some("border-radius"),
        "borderTopLeftRadius" | "border-top-left-radius" | "topLeftRadius" => {
            Some("border-top-left-radius")
        }
        "borderTopRightRadius" | "border-top-right-radius" | "topRightRadius" => {
            Some("border-top-right-radius")
        }
        "borderBottomLeftRadius" | "border-bottom-left-radius" | "bottomLeftRadius" => {
            Some("border-bottom-left-radius")
        }
        "borderBottomRightRadius" | "border-bottom-right-radius" | "bottomRightRadius" => {
            Some("border-bottom-right-radius")
        }
        "borderStartStartRadius" | "border-start-start-radius" | "topStartRadius" => {
            Some("border-start-start-radius")
        }
        "borderStartEndRadius" | "border-start-end-radius" | "topEndRadius" => {
            Some("border-start-end-radius")
        }
        "borderEndStartRadius" | "border-end-start-radius" | "bottomStartRadius" => {
            Some("border-end-start-radius")
        }
        "borderEndEndRadius" | "border-end-end-radius" | "bottomEndRadius" => {
            Some("border-end-end-radius")
        }
        "background" | "backgroundColor" | "background-color" => Some("background-color"),
        "color" | "textColor" => Some("color"),
        "fontSize" | "font-size" => Some("font-size"),
        "fontWeight" | "font-weight" => Some("font-weight"),
        "textAlign" | "text-align" => Some("text-align"),
        "width" => Some("width"),
        "height" => Some("height"),
        "minWidth" | "min-width" => Some("min-width"),
        "minHeight" | "min-height" => Some("min-height"),
        "maxWidth" | "max-width" => Some("max-width"),
        "maxHeight" | "max-height" => Some("max-height"),
        "gap" => Some("gap"),
        "alignItems" | "align-items" => Some("align-items"),
        "alignSelf" | "align-self" => Some("align-self"),
        "justifyContent" | "justify-content" => Some("justify-content"),
        "justifySelf" | "justify-self" => Some("justify-self"),
        "cursor" => Some("cursor"),
        "position" => Some("position"),
        "top" => Some("top"),
        "left" => Some("left"),
        "right" => Some("right"),
        "bottom" => Some("bottom"),
        "inset" => Some("inset"),
        "insetInlineStart" | "inset-inline-start" | "insetStart" | "inset-start" | "start" => {
            Some("inset-inline-start")
        }
        "insetInlineEnd" | "inset-inline-end" | "insetEnd" | "inset-end" | "end" => {
            Some("inset-inline-end")
        }
        "insetInline" | "inset-inline" => Some("inset-inline"),
        "insetBlockStart" | "inset-block-start" => Some("inset-block-start"),
        "insetBlockEnd" | "inset-block-end" => Some("inset-block-end"),
        "insetBlock" | "inset-block" => Some("inset-block"),
        "zIndex" | "z-index" => Some("z-index"),
        "opacity" => Some("opacity"),
        "boxShadow" | "shadow" | "box-shadow" => Some("box-shadow"),
        "display" => Some("display"),
        "flexDirection" | "flex-direction" => Some("flex-direction"),
        "flex" | "flexGrow" | "flex-grow" | "flex_grow" => Some("flex-grow"),
        "flexShrink" | "flex-shrink" | "flex_shrink" => Some("flex-shrink"),
        "flexWrap" | "flex-wrap" | "flex_wrap" => Some("flex-wrap"),
        "overflow" => Some("overflow"),
        "overflowX" | "overflow-x" => Some("overflow-x"),
        "overflowY" | "overflow-y" => Some("overflow-y"),
        "lineClamp" | "line-clamp" => Some("line-clamp"),
        "letterSpacing" | "letter-spacing" => Some("letter-spacing"),
        "lineHeight" | "line-height" => Some("line-height"),
        "fontFamily" | "font-family" => Some("font-family"),
        "textTransform" | "text-transform" => Some("text-transform"),
        "textDecoration" | "text-decoration" => Some("text-decoration"),
        "aspectRatio" | "aspect-ratio" => Some("aspect-ratio"),
        "boxSizing" | "box-sizing" => Some("box-sizing"),
        "userSelect" | "user-select" => Some("user-select"),
        "pointerEvents" | "pointer-events" => Some("pointer-events"),
        "whiteSpace" | "white-space" => Some("white-space"),
        "wordBreak" | "word-break" => Some("word-break"),
        "transform" => Some("transform"),
        "transition" => Some("transition"),
        "backdropFilter" | "backdrop-filter" => Some("backdrop-filter"),
        _ => None,
    }
}

/// Normalizes a CSS property value for atomic class emission.
pub fn canonicalize_css_value<'a>(css_prop: &str, raw_val: &'a str) -> Cow<'a, str> {
    let trimmed = raw_val.trim();
    match css_prop {
        "padding"
        | "padding-left"
        | "padding-top"
        | "padding-right"
        | "padding-bottom"
        | "padding-inline-start"
        | "padding-inline-end"
        | "padding-inline"
        | "padding-block-start"
        | "padding-block-end"
        | "padding-block"
        | "margin"
        | "margin-left"
        | "margin-top"
        | "margin-right"
        | "margin-bottom"
        | "margin-inline-start"
        | "margin-inline-end"
        | "margin-inline"
        | "margin-block-start"
        | "margin-block-end"
        | "margin-block"
        | "border-radius"
        | "border-top-left-radius"
        | "border-top-right-radius"
        | "border-bottom-left-radius"
        | "border-bottom-right-radius"
        | "border-start-start-radius"
        | "border-start-end-radius"
        | "border-end-start-radius"
        | "border-end-end-radius"
        | "font-size"
        | "gap"
        | "width"
        | "height"
        | "min-width"
        | "min-height"
        | "max-width"
        | "max-height"
        | "top"
        | "left"
        | "right"
        | "bottom"
        | "inset"
        | "inset-inline-start"
        | "inset-inline-end"
        | "inset-inline"
        | "inset-block-start"
        | "inset-block-end"
        | "inset-block"
        | "border-width"
        | "border-top-width"
        | "border-bottom-width"
        | "border-left-width"
        | "border-right-width"
        | "border-inline-width"
        | "border-inline-start-width"
        | "border-inline-end-width" => {
            if !trimmed.is_empty() && trimmed.bytes().all(|b| b.is_ascii_digit()) {
                Cow::Owned(format!("{}px", trimmed))
            } else {
                Cow::Borrowed(trimmed)
            }
        }
        "flex-direction" => {
            if trimmed == "horizontal" || trimmed == "row" {
                Cow::Borrowed("row")
            } else if trimmed == "vertical" || trimmed == "column" {
                Cow::Borrowed("column")
            } else {
                Cow::Borrowed(trimmed)
            }
        }
        "box-shadow" => {
            if trimmed.starts_with('{') && trimmed.ends_with('}') {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
                    let x = v.get("x").and_then(|n| n.as_f64()).unwrap_or(0.0);
                    let y = v.get("y").and_then(|n| n.as_f64()).unwrap_or(0.0);
                    let blur = v
                        .get("radius")
                        .or_else(|| v.get("blur"))
                        .and_then(|n| n.as_f64())
                        .unwrap_or(0.0);
                    let spread = v.get("spread").and_then(|n| n.as_f64()).unwrap_or(0.0);
                    let color =
                        v.get("color").and_then(|s| s.as_str()).unwrap_or("rgba(0,0,0,0.1)");
                    let opacity = v.get("opacity").and_then(|n| n.as_f64());

                    let final_color: Cow<'_, str> = if let Some(op) = opacity {
                        if color.starts_with('#') && color.len() == 7 {
                            let r = u8::from_str_radix(&color[1..3], 16).unwrap_or(0);
                            let g = u8::from_str_radix(&color[3..5], 16).unwrap_or(0);
                            let b = u8::from_str_radix(&color[5..7], 16).unwrap_or(0);
                            Cow::Owned(format!("rgba({}, {}, {}, {})", r, g, b, op))
                        } else {
                            Cow::Borrowed(color)
                        }
                    } else {
                        Cow::Borrowed(color)
                    };

                    if spread != 0.0 {
                        Cow::Owned(format!(
                            "{}px {}px {}px {}px {}",
                            x, y, blur, spread, final_color
                        ))
                    } else {
                        Cow::Owned(format!("{}px {}px {}px {}", x, y, blur, final_color))
                    }
                } else {
                    Cow::Borrowed(trimmed)
                }
            } else {
                Cow::Borrowed(trimmed)
            }
        }
        _ => Cow::Borrowed(trimmed),
    }
}

impl AtomicStyleRegistry {
    pub fn new(mode: CompilationMode) -> Self {
        Self { rules: HashMap::new(), lookup: HashMap::new(), mode }
    }

    /// Ingests design tokens dynamically from a DTCG tokens JSON string.
    pub fn from_tokens_json(&mut self, json_str: &str) {
        let is_dev = self.mode == CompilationMode::Development;
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) {
            if let Some(obj) = val.as_object() {
                for (group_name, group_val) in obj {
                    if group_name.starts_with('$') {
                        continue;
                    }
                    if let Some(tokens) = group_val.as_object() {
                        for (token_name, token_def) in tokens {
                            let var_ref = format!("var(--{}-{})", group_name, token_name);
                            let raw_val = token_def.get("$value").and_then(|v| v.as_str());
                            match group_name.as_str() {
                                "color" => {
                                    self.register_rule("background-color", &var_ref, None, is_dev);
                                    self.register_rule("color", &var_ref, None, is_dev);
                                    self.register_rule("border-color", &var_ref, None, is_dev);
                                }
                                "space" | "spacing" => {
                                    self.register_rule("padding", &var_ref, None, is_dev);
                                    self.register_rule("margin", &var_ref, None, is_dev);
                                    self.register_rule("gap", &var_ref, None, is_dev);
                                    if let Some(v) = raw_val {
                                        self.register_rule("padding", v, None, is_dev);
                                        self.register_rule("margin", v, None, is_dev);
                                        self.register_rule("gap", v, None, is_dev);
                                    }
                                }
                                "radius" | "radii" => {
                                    self.register_rule("border-radius", &var_ref, None, is_dev);
                                    if let Some(v) = raw_val {
                                        self.register_rule("border-radius", v, None, is_dev);
                                    }
                                }
                                "shadow" => {
                                    self.register_rule("box-shadow", &var_ref, None, is_dev);
                                    if let Some(v) = raw_val {
                                        self.register_rule("box-shadow", v, None, is_dev);
                                    }
                                }
                                "text" => {
                                    self.register_rule("font-size", &var_ref, None, is_dev);
                                    if let Some(v) = raw_val {
                                        self.register_rule("font-size", v, None, is_dev);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
    }

    /// Reconstructs the atomic registry from a precompiled Protobuf StyleSheet.
    pub fn from_stylesheet(sheet: &StyleSheet, mode: CompilationMode) -> Self {
        let mut reg = Self::new(mode);
        for layer in sheet.layers() {
            if layer.layer() == Layer::Atomic || layer.layer_name() == "atomic" {
                reg.from_style_layer(&layer);
            }
        }
        reg
    }

    /// Ingests atomic rules directly from a precompiled StyleLayer view.
    pub fn from_style_layer(&mut self, layer: &layout_rust_proto::StyleLayerView<'_>) {
        let is_dev = self.mode == CompilationMode::Development;
        for cls in layer.classes() {
            if cls.has_base_style() {
                let ls = cls.base_style();
                if ls.has_width() {
                    if let Some(w) = crate::html::values::format_dimension_value(&ls.width()) {
                        self.register_rule("width", &w, None, is_dev);
                    }
                }
                if ls.has_height() {
                    if let Some(h) = crate::html::values::format_dimension_value(&ls.height()) {
                        self.register_rule("height", &h, None, is_dev);
                    }
                }
                if ls.has_background_color() {
                    if let Some(c) = crate::html::values::format_color_value(&ls.background_color())
                    {
                        self.register_rule("background-color", &c, None, is_dev);
                    }
                }
            }
        }
    }

    /// Ingests atomic rules directly from a CSS string (e.g. from @layer atomic).
    pub fn from_css_content(&mut self, css_content: &str) {
        let cleaned = preprocess_css(css_content);
        let (selectors, rules) = parse_css_from_cleaned_ordered(&cleaned);
        for sel in selectors {
            let clean = sel.trim_start_matches('.');
            let (class_name, pseudo) = if let Some(idx) = clean.find(':') {
                (&clean[..idx], Some(&clean[idx + 1..]))
            } else {
                (clean, None)
            };
            if let Some(props) = rules.get(&sel) {
                // An atomic class carries one declaration; if a stylesheet
                // hands us more than one under the same class, the last one
                // in key order wins, the same way in every process.
                let mut ordered: Vec<(&String, &String)> = props.iter().collect();
                ordered.sort_by(|(a, _), (b, _)| a.cmp(b));
                for (prop, val) in ordered {
                    let norm_prop = prop.trim().to_ascii_lowercase();
                    let norm_val = canonicalize_css_value(&norm_prop, val);
                    let signature = format!(
                        "{}:{}:{:?}",
                        norm_prop,
                        norm_val,
                        pseudo.map(|p| p.trim().to_ascii_lowercase())
                    );
                    let rule = AtomicRule {
                        class_name: class_name.to_string(),
                        property: norm_prop,
                        value: norm_val.into_owned(),
                        pseudo: pseudo.map(|p| p.to_string()),
                        inline: false,
                        media: None,
                        media_order: 0,
                    };
                    self.rules.insert(class_name.to_string(), rule);
                    self.lookup.insert(signature, class_name.to_string());
                }
            }
        }
    }

    /// Registers a single CSS property-value rule and returns its atomic class name.
    pub fn register_rule(
        &mut self,
        property: &str,
        value: &str,
        pseudo: Option<&str>,
        is_dev: bool,
    ) -> String {
        let norm_prop = property.trim().to_ascii_lowercase();
        let norm_val = canonicalize_css_value(&norm_prop, value);
        let signature = format!(
            "{}:{}:{:?}",
            norm_prop,
            norm_val,
            pseudo.map(|p| p.trim().to_ascii_lowercase())
        );

        if let Some(existing_cls) = self.lookup.get(&signature) {
            return existing_cls.clone();
        }

        let class_name =
            crate::base62::generate_atomic_class_name(&norm_prop, &norm_val, pseudo, is_dev);
        let rule = AtomicRule {
            class_name: class_name.clone(),
            property: norm_prop,
            value: norm_val.into_owned(),
            pseudo: pseudo.map(|p| p.to_string()),
            inline: false,
            media: None,
            media_order: 0,
        };

        self.rules.insert(class_name.clone(), rule);
        self.lookup.insert(signature, class_name.clone());
        class_name
    }

    /// Extracts atomic style rules directly from a strongly typed UPB UIScreen.
    pub fn extract_rules_from_upb_screen(&mut self, screen: &layout_rust_proto::UIScreenView<'_>) {
        self.extract_rules_from_upb_node(&screen.root(), None);
    }

    /// Recursively registers all static style rules present across a strongly typed UPB UINode
    /// tree.
    pub fn extract_rules_from_upb_node(
        &mut self,
        node: &layout_rust_proto::UINodeView<'_>,
        pseudo: Option<&str>,
    ) {
        let is_dev = self.mode == CompilationMode::Development;

        if node.has_layout_style() {
            let ls = node.layout_style();
            if ls.has_width() {
                if let Some(w) = crate::html::values::format_dimension_value(&ls.width()) {
                    self.register_rule("width", &w, pseudo, is_dev);
                }
            }
            if ls.has_height() {
                if let Some(h) = crate::html::values::format_dimension_value(&ls.height()) {
                    self.register_rule("height", &h, pseudo, is_dev);
                }
            }
            for (has, dim, prop) in [
                (ls.has_min_width(), ls.min_width(), "min-width"),
                (ls.has_min_height(), ls.min_height(), "min-height"),
                (ls.has_max_width(), ls.max_width(), "max-width"),
                (ls.has_max_height(), ls.max_height(), "max-height"),
            ] {
                if !has {
                    continue;
                }
                if let Some(v) = crate::html::values::format_dimension_value(&dim) {
                    self.register_rule(prop, &v, pseudo, is_dev);
                }
            }
            if ls.flex_grow() > 0.0 {
                self.register_rule("flex-grow", &format!("{}", ls.flex_grow()), pseudo, is_dev);
                self.register_rule("flex-basis", "0%", pseudo, is_dev);
                if !ls.has_min_width() {
                    self.register_rule("min-width", "0px", pseudo, is_dev);
                }
                if !ls.has_min_height() {
                    self.register_rule("min-height", "0px", pseudo, is_dev);
                }
            }
            if ls.has_flex_shrink() && ls.flex_shrink() >= 0.0 {
                self.register_rule("flex-shrink", &format!("{}", ls.flex_shrink()), pseudo, is_dev);
            }
            if ls.flex_wrap() {
                let wrap = if ls.flex_wrap_reverse() { "wrap-reverse" } else { "wrap" };
                self.register_rule("flex-wrap", wrap, pseudo, is_dev);
            }
            if ls.has_padding() {
                let p = ls.padding();
                if p.has_top()
                    || p.has_right()
                    || p.has_bottom()
                    || p.has_left()
                    || (!p.has_start() && !p.has_end())
                {
                    let t = crate::html::values::format_dimension_value(&p.top())
                        .unwrap_or_else(|| "0px".to_string());
                    let r = crate::html::values::format_dimension_value(&p.right())
                        .unwrap_or_else(|| "0px".to_string());
                    let b = crate::html::values::format_dimension_value(&p.bottom())
                        .unwrap_or_else(|| "0px".to_string());
                    let l = crate::html::values::format_dimension_value(&p.left())
                        .unwrap_or_else(|| "0px".to_string());
                    if t == r && r == b && b == l {
                        self.register_rule("padding", &t, pseudo, is_dev);
                    } else {
                        let p_str = format!("{} {} {} {}", t, r, b, l);
                        self.register_rule("padding", &p_str, pseudo, is_dev);
                    }
                }
            }
            if ls.has_margin() {
                let m = ls.margin();
                if m.has_top()
                    || m.has_right()
                    || m.has_bottom()
                    || m.has_left()
                    || (!m.has_start() && !m.has_end())
                {
                    let t = crate::html::values::format_dimension_value(&m.top())
                        .unwrap_or_else(|| "0px".to_string());
                    let r = crate::html::values::format_dimension_value(&m.right())
                        .unwrap_or_else(|| "0px".to_string());
                    let b = crate::html::values::format_dimension_value(&m.bottom())
                        .unwrap_or_else(|| "0px".to_string());
                    let l = crate::html::values::format_dimension_value(&m.left())
                        .unwrap_or_else(|| "0px".to_string());
                    if t == r && r == b && b == l {
                        self.register_rule("margin", &t, pseudo, is_dev);
                    } else {
                        let m_str = format!("{} {} {} {}", t, r, b, l);
                        self.register_rule("margin", &m_str, pseudo, is_dev);
                    }
                }
            }
            if ls.has_gap() {
                if let Some(g) = crate::html::values::format_dimension_value(&ls.gap()) {
                    self.register_rule("gap", &g, pseudo, is_dev);
                }
            }
            if !ls.direction().is_unset() {
                let d_val = aether_style_kv::flex_axis(ls.direction())
                    .unwrap_or(aether_style_kv::FlexAxis::Column)
                    .as_css_str();
                let d_val =
                    if ls.flex_reverse() { format!("{d_val}-reverse") } else { d_val.to_string() };
                self.register_rule("flex-direction", &d_val, pseudo, is_dev);
            }
            if !ls.justify_content().is_unset() {
                let j = ls.justify_content();
                let css_val = aether_style_kv::justify_content_of(j)
                    .map(|v| v.as_css_str())
                    .unwrap_or(j.css());
                self.register_rule("justify-content", css_val, pseudo, is_dev);
            }
            if !ls.align_self().is_unset() {
                let a = ls.align_self();
                let css_val =
                    aether_style_kv::align_self_of(a).map(|v| v.as_css_str()).unwrap_or(a.css());
                self.register_rule("align-self", css_val, pseudo, is_dev);
            }
            for (prop, raw) in
                [("justify-items", ls.justify_items()), ("justify-self", ls.justify_self())]
            {
                if !raw.is_unset() {
                    let css_val = aether_style_kv::align_items_of(raw)
                        .map(|a| a.as_css_str())
                        .unwrap_or(raw.css());
                    self.register_rule(prop, css_val, pseudo, is_dev);
                }
            }
            if !ls.cursor().is_unset() {
                self.register_rule("cursor", ls.cursor().css(), pseudo, is_dev);
            }
            if !ls.pointer_events().is_unset() {
                self.register_rule("pointer-events", ls.pointer_events().css(), pseudo, is_dev);
            }
            if ls.has_background_color() {
                if let Some(bg) = crate::html::values::format_color_value(&ls.background_color()) {
                    self.register_rule("background", &bg, pseudo, is_dev);
                }
            }
            if ls.has_radius() {
                let rad = ls.radius();
                if rad.has_top_left()
                    || rad.has_top_right()
                    || rad.has_bottom_right()
                    || rad.has_bottom_left()
                    || (!rad.has_top_start()
                        && !rad.has_top_end()
                        && !rad.has_bottom_start()
                        && !rad.has_bottom_end())
                {
                    let tl = crate::html::values::format_dimension_value(&rad.top_left())
                        .unwrap_or_else(|| "0px".to_string());
                    let tr = crate::html::values::format_dimension_value(&rad.top_right())
                        .unwrap_or_else(|| "0px".to_string());
                    let br = crate::html::values::format_dimension_value(&rad.bottom_right())
                        .unwrap_or_else(|| "0px".to_string());
                    let bl = crate::html::values::format_dimension_value(&rad.bottom_left())
                        .unwrap_or_else(|| "0px".to_string());
                    if tl == tr && tr == br && br == bl {
                        self.register_rule("border-radius", &tl, pseudo, is_dev);
                    } else {
                        let r_str = format!("{} {} {} {}", tl, tr, br, bl);
                        self.register_rule("border-radius", &r_str, pseudo, is_dev);
                    }
                }
            }
            if ls.has_text_style() {
                let ts = ls.text_style();
                if let Some(fs) = crate::html::values::format_dimension_value(&ts.font_size()) {
                    self.register_rule("font-size", &fs, pseudo, is_dev);
                }
                if let Some(col) = crate::html::values::format_color_value(&ts.color()) {
                    self.register_rule("color", &col, pseudo, is_dev);
                }
                if ts.font_weight() > 0 {
                    self.register_rule(
                        "font-weight",
                        &ts.font_weight().to_string(),
                        pseudo,
                        is_dev,
                    );
                }
                if let Some(lh) = crate::html::values::format_dimension_value(&ts.line_height()) {
                    self.register_rule("line-height", &lh, pseudo, is_dev);
                }
                if let Some(ls_dim) =
                    crate::html::values::format_dimension_value(&ts.letter_spacing())
                {
                    self.register_rule("letter-spacing", &ls_dim, pseudo, is_dev);
                }
                if !ts.text_shadows().is_empty() {
                    let mut shadows = Vec::new();
                    for s in ts.text_shadows().iter() {
                        let col = crate::html::values::format_color_value(&s.color())
                            .unwrap_or_else(|| "rgba(0,0,0,0.1)".to_string());
                        let ox = crate::html::values::format_dimension_value(&s.offset_x())
                            .unwrap_or_else(|| "0px".to_string());
                        let oy = crate::html::values::format_dimension_value(&s.offset_y())
                            .unwrap_or_else(|| "0px".to_string());
                        let blur = crate::html::values::format_dimension_value(&s.blur_radius())
                            .unwrap_or_else(|| "0px".to_string());
                        if (col.starts_with("var(") || col.starts_with("--") || col == "none")
                            && ox == "0px"
                            && oy == "0px"
                            && blur == "0px"
                        {
                            shadows.push(col);
                        } else if blur != "0px" {
                            shadows.push(format!("{ox} {oy} {blur} {col}"));
                        } else {
                            shadows.push(format!("{ox} {oy} {col}"));
                        }
                    }
                    let shadow_str = shadows.join(", ");
                    if !shadow_str.is_empty() {
                        self.register_rule("text-shadow", &shadow_str, pseudo, is_dev);
                    }
                }
            }
            if !ls.box_shadows().is_empty() {
                let mut shadows = Vec::new();
                for bs in ls.box_shadows().iter() {
                    let col = crate::html::values::format_color_value(&bs.color())
                        .unwrap_or_else(|| "rgba(0,0,0,0.1)".to_string());
                    let ox = crate::html::values::format_dimension_value(&bs.offset_x())
                        .unwrap_or_else(|| "0px".to_string());
                    let oy = crate::html::values::format_dimension_value(&bs.offset_y())
                        .unwrap_or_else(|| "0px".to_string());
                    let blur = crate::html::values::format_dimension_value(&bs.blur_radius())
                        .unwrap_or_else(|| "0px".to_string());
                    let spread = crate::html::values::format_dimension_value(&bs.spread_radius())
                        .unwrap_or_else(|| "0px".to_string());
                    if (col.starts_with("var(") || col.starts_with("--") || col == "none")
                        && ox == "0px"
                        && oy == "0px"
                        && blur == "0px"
                        && spread == "0px"
                    {
                        shadows.push(col);
                    } else if spread != "0px" {
                        shadows.push(format!("{} {} {} {} {}", ox, oy, blur, spread, col));
                    } else {
                        shadows.push(format!("{} {} {} {}", ox, oy, blur, col));
                    }
                }
                let shadow_str = shadows.join(", ");
                if !shadow_str.is_empty() {
                    self.register_rule("box-shadow", &shadow_str, pseudo, is_dev);
                }
            }
        }

        let align_items = crate::resolve_align_items(node);
        if !align_items.is_empty() {
            let css_val = aether_style_kv::parse_align_items(align_items)
                .map(|v| v.as_css_str())
                .unwrap_or(align_items);
            self.register_rule("align-items", css_val, pseudo, is_dev);
        }
        let justify_content = crate::resolve_justify_content(node);
        if !justify_content.is_empty() {
            let css_val = aether_style_kv::parse_justify_content(justify_content)
                .map(|v| v.as_css_str())
                .unwrap_or(justify_content);
            self.register_rule("justify-content", css_val, pseudo, is_dev);
        }

        if node.has_hover_style() {
            self.extract_rules_from_upb_node(&node.hover_style(), Some("hover"));
        }
        if node.has_active_style() {
            self.extract_rules_from_upb_node(&node.active_style(), Some("active"));
        }

        for child in node.children().iter() {
            self.extract_rules_from_upb_node(&child, pseudo);
        }
    }

    /// Merges another registry into self, deduplicating identical rules.
    pub fn merge(&mut self, other: &AtomicStyleRegistry) {
        for (class_name, rule) in &other.rules {
            self.rules.entry(class_name.clone()).or_insert_with(|| rule.clone());
        }
        for (signature, class_name) in &other.lookup {
            self.lookup.entry(signature.clone()).or_insert_with(|| class_name.clone());
        }
    }

    /// Extends self with a slice of atomic rules.
    pub fn extend_rules(&mut self, rules: &[AtomicRule]) {
        for rule in rules {
            let signature = format!(
                "{}:{}:{:?}",
                rule.property,
                rule.value,
                rule.pseudo.as_deref().map(|p| p.trim().to_ascii_lowercase())
            );
            self.rules.entry(rule.class_name.clone()).or_insert_with(|| rule.clone());
            self.lookup.entry(signature).or_insert_with(|| rule.class_name.clone());
        }
    }

    /// Returns a list of all atomic rules currently registered.
    pub fn get_rules(&self) -> Vec<AtomicRule> {
        self.rules.values().cloned().collect()
    }

    /// Consumes the registry and returns all atomic rules.
    pub fn into_rules(self) -> Vec<AtomicRule> {
        self.rules.into_values().collect()
    }

    /// Freezes the current registry into an immutable lookup map for server-side JIT serving.
    pub fn freeze(&self) -> FrozenAtomicRegistry {
        FrozenAtomicRegistry {
            lookup: self.lookup.clone(),
            mode: self.mode,
            web: None,
            icons: None,
            global_classes: std::sync::Arc::new(self.rules.keys().cloned().collect()),
        }
    }

    /// Converts all registered atomic rules into a distinct StyleLayer and CSS string.
    pub fn to_style_layer(&self) -> (StyleLayer, String) {
        let mut layer = StyleLayer::new();
        layer.set_layer(Layer::Atomic);
        layer.set_layer_name("atomic".to_string());

        let mut css_out = String::from("/* --- Compiled Atomic Utility Classes --- */\n");

        let mut sorted_rules: Vec<_> = self.rules.values().collect();
        sorted_rules.sort_by_key(|r| crate::atomic::rule_order_key(r));

        for rule in sorted_rules {
            let mut style_cls = StyleClass::new();
            style_cls.set_class_name(rule.class_name.clone());
            style_cls.set_layer(Layer::Atomic);
            {
                let mut props = HashMap::with_capacity(1);
                props.insert(rule.property.clone(), rule.value.clone());
                if let Some(ls) = lower_css_props_to_layout_style(&props) {
                    match rule.pseudo.as_deref().map(|p| p.trim().to_ascii_lowercase()).as_deref() {
                        None => style_cls.set_base_style(ls),
                        Some("hover") => style_cls.set_hover_style(ls),
                        Some("active") => style_cls.set_active_style(ls),
                        Some("focus") | Some("focus-visible") => style_cls.set_focus_style(ls),
                        Some(_) => {}
                    }
                }
            }
            layer.classes_mut().push(style_cls);

            if let Some(pseudo) = &rule.pseudo {
                css_out.push_str(&format!(
                    "  .{}:{} {{ {}: {}; }}\n",
                    rule.class_name, pseudo, rule.property, rule.value
                ));
            } else {
                css_out.push_str(&format!(
                    "  .{} {{ {}: {}; }}\n",
                    rule.class_name, rule.property, rule.value
                ));
            }
        }

        (layer, css_out)
    }

    /// Emits the combined global stylesheet (Base Resets + Tokens + Deduplicated Atomic Rules).
    pub fn emit_global_css(&self, base_css: &str) -> (String, String) {
        let mut out = String::with_capacity(base_css.len() + 16384);
        if !base_css.contains("@layer") {
            out.push_str(crate::atomic::LAYER_ORDER);
            out.push_str("\n\n");
        }
        out.push_str(base_css);
        out.push_str("\n\n");
        out.push_str(&crate::atomic::format_layers(self.rules.values()));

        let hash = crate::fnv1a_32_hex(out.as_bytes());
        (out, hash)
    }
}

impl FrozenAtomicRegistry {
    pub fn new(mode: CompilationMode) -> Self {
        Self { mode, ..Default::default() }
    }

    /// Resolves app classes against `sheet` (the bundle's `StyleSheet`, `style_rules.latest.pb`).
    pub fn with_web_styles(mut self, sheet: layout_rust_proto::StyleSheetView<'_>) -> Self {
        self.web = Some(std::sync::Arc::new(crate::atomic::WebStyles::from_stylesheet(sheet)));
        self
    }

    /// Attaches a compiled [`crate::html::icon::WebIconBundle`] (`icons.latest.pb` + optional
    /// `sys.icon.*` token overrides) so SSR emits `<symbol>` sprites for custom SVGs, web
    /// overrides, styled catalog glyphs, and `material:<name>` symbols.
    pub fn with_icon_bundle(
        mut self,
        bundle: layout_rust_proto::IconBundleView<'_>,
        tokens: Option<layout_rust_proto::DesignTokensView<'_>>,
    ) -> Self {
        self.icons =
            Some(std::sync::Arc::new(crate::html::icon::WebIconBundle::from_proto(bundle, tokens)));
        self
    }

    /// [`Self::with_web_styles`] from `styles_dir/style_rules.latest.pb`, plus
    /// [`Self::with_icon_bundle`] from sibling `icons/icons.latest.pb` when present; unchanged
    /// when absent.
    pub fn with_web_styles_from_dir(self, styles_dir: &std::path::Path) -> Self {
        let path = styles_dir.join(aether_common::native_assets::STYLE_RULES_FILE);
        let mut out = match std::fs::read(path)
            .ok()
            .and_then(|b| <StyleSheet as protobuf::Parse>::parse(&b).ok())
        {
            Some(sheet) => self.with_web_styles(sheet.as_view()),
            None => self,
        };
        if let Some(aether_dir) = styles_dir.parent() {
            let icons_pb = aether_dir.join("icons").join(
                aether_common::native_assets::icons_bundle_file_name(
                    aether_common::native_assets::LATEST,
                ),
            );
            if let Some(ib) = std::fs::read(&icons_pb)
                .ok()
                .and_then(|b| <layout_rust_proto::IconBundle as protobuf::Parse>::parse(&b).ok())
            {
                let tokens_opt = std::fs::read(styles_dir.join(
                    aether_common::native_assets::tokens_file_name(
                        "web",
                        aether_common::native_assets::LATEST,
                    ),
                ))
                .or_else(|_| std::fs::read(styles_dir.join("tokens.latest.pb")))
                .ok()
                .and_then(|b| <layout_rust_proto::DesignTokens as protobuf::Parse>::parse(&b).ok());
                out = out.with_icon_bundle(ib.as_view(), tokens_opt.as_ref().map(|t| t.as_view()));
            }
        }
        out
    }

    /// The app rules SSR resolves against; empty when none were loaded.
    pub fn web_styles(&self) -> &crate::atomic::WebStyles {
        static EMPTY: std::sync::OnceLock<crate::atomic::WebStyles> = std::sync::OnceLock::new();
        self.web.as_deref().unwrap_or_else(|| EMPTY.get_or_init(Default::default))
    }

    /// Looks up an atomic class name for a given CSS property and value.
    pub fn lookup_class(&self, prop: &str, val: &str) -> Option<&str> {
        let norm_val = canonicalize_css_value(prop, val);
        let mut buf = [0u8; 128];
        let needed = prop.len() + norm_val.len() + 6;
        if needed <= buf.len() {
            let mut cursor = 0;
            buf[cursor..cursor + prop.len()].copy_from_slice(prop.as_bytes());
            cursor += prop.len();
            buf[cursor] = b':';
            cursor += 1;
            buf[cursor..cursor + norm_val.len()].copy_from_slice(norm_val.as_bytes());
            cursor += norm_val.len();
            buf[cursor..cursor + 5].copy_from_slice(b":None");
            cursor += 5;
            if let Ok(sig_str) = std::str::from_utf8(&buf[..cursor]) {
                return self.lookup.get(sig_str).map(|s| s.as_str());
            }
        }
        let signature = format!("{}:{}:None", prop, norm_val);
        self.lookup.get(&signature).map(|s| s.as_str())
    }

    /// Reconstructs FrozenAtomicRegistry from a precompiled Protobuf StyleSheet.
    pub fn from_stylesheet(sheet: &StyleSheet, mode: CompilationMode) -> Self {
        let mut frozen = AtomicStyleRegistry::from_stylesheet(sheet, mode).freeze();
        // Every atomic class the global stylesheet was built with, which the lossy
        // re-registration above does not recover.
        let mut global: HashSet<String> = (*frozen.global_classes).clone();
        for layer in sheet.layers() {
            if layer.layer() == Layer::Atomic || layer.layer_name() == "atomic" {
                for cls in layer.classes() {
                    global.insert(cls.class_name().to_str().unwrap_or_default().to_string());
                }
            }
        }
        frozen.global_classes = std::sync::Arc::new(global);
        frozen
    }

    /// Ingests atomic rules directly from a CSS string (e.g. from @layer atomic).
    pub fn from_css_content(css_content: &str, mode: CompilationMode) -> Self {
        let mut reg = AtomicStyleRegistry::new(mode);
        reg.from_css_content(css_content);
        reg.freeze()
    }

    /// Reconstructs FrozenAtomicRegistry from a ProtoStylesheet.
    pub fn from_proto_stylesheet(
        proto: &repository_bundle_rust_proto::ProtoStylesheet,
        mode: CompilationMode,
    ) -> Self {
        let content = proto.style_content().to_str().unwrap_or("");
        Self::from_css_content(content, mode)
    }
}

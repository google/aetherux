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

//! Inline character-range styled text lowering (`StyledRun`): folds nested
//! inline typography elements (`<strong>`, `<b>`, `<em>`, `<i>`, `<u>`, `<s>`,
//! `<del>`, `<ins>`, `<code>`, `<mark>`, `<small>`, `<sub>`, `<sup>`, `<kbd>`,
//! `<samp>`, `<var>`, `<q>`, `<span>`, `<Text>`, `<a>`, `<Link>`) inside a
//! `NODE_TYPE_TEXT` parent into a single `text_value` string and UTF-16
//! `[start_index, length)` `styled_runs` entries with zero child `UINode`
//! allocations. A static `<img>` among them becomes an inline attachment (a
//! U+FFFC in the text), and `onClick` / `onLongPress` handlers on an inline
//! element become the actions of its runs.

use super::*;

impl<'a> Lowerer<'a> {
    /// Attempts to fold a `NODE_TYPE_TEXT` element's nested inline children
    /// (`<strong>`, `<b>`, `<em>`, `<i>`, `<u>`, `<s>`, `<del>`, `<ins>`,
    /// `<code>`, `<mark>`, `<small>`, `<sub>`, `<sup>`, `<kbd>`, `<samp>`,
    /// `<var>`, `<q>`, `<span>`, `<Text>`, `<a>`, `<Link>`) into the parent
    /// node's `text_value` and `styled_runs` (UTF-16 `[start_index, length)`
    /// ranges) with zero child `UINode` allocations.
    ///
    /// Returns `false` without mutating `node` if any descendant is a dynamic
    /// expression (`{state.x}`), a non-inline element (`<br />`, block tags,
    /// components), or carries attributes that `StyledRun` does not represent
    /// (`id`, `data-*`, `aria-*`, `title`, `dateTime`, CSS token variables in
    /// inline `style`, etc.), allowing the caller to fall back to standard
    /// child `UINode` lowering.
    pub(super) fn try_lower_static_inline_styled_runs(
        &mut self,
        children: &'a [JSXChild<'a>],
        node: &mut UINodeMut<'_>,
    ) -> bool {
        let mut full_text = String::new();
        let mut utf16_cursor: i32 = 0;
        let mut runs: Vec<PendingStyledRun> = Vec::new();
        let root_style = InheritedInlineStyle::default();

        if !self.collect_static_inline_runs(
            children,
            &root_style,
            0,
            &mut full_text,
            &mut utf16_cursor,
            &mut runs,
        ) {
            return false;
        }

        if runs.is_empty() || full_text.is_empty() {
            return false;
        }

        // Handlers lower once each, however many runs their element spans.
        let mut lowered: HashMap<(usize, &'static str), Option<layout_rust_proto::Action>> =
            HashMap::new();
        for run in &runs {
            for handler in &run.style.handlers {
                let key = (std::ptr::from_ref(handler.expr) as usize, handler.trigger);
                if lowered.contains_key(&key) {
                    continue;
                }
                let action = self
                    .lower_handler("span", handler.trigger, handler.expr, handler.expr.span().start)
                    .map(|l| Self::lowered_action_proto(&l));
                lowered.insert(key, action);
            }
        }

        node.set_text_value(&full_text);
        let mut styled_runs = node.styled_runs_mut();
        for run in runs {
            let mut r = styled_runs.push_default();
            r.set_start_index(run.start_utf16);
            r.set_length(run.len_utf16);
            if let Some(fs) = run.style.font_size {
                r.set_font_size(fs);
            }
            if let Some(fc) = run.style.font_color {
                r.set_font_color(fc);
            }
            if run.style.italic {
                r.set_italic(true);
            }
            if let Some(w) = run.style.weight {
                r.set_weight(w);
            }
            if !run.style.underline.is_empty() {
                r.set_underline(&run.style.underline);
            }
            if run.style.strikethrough {
                r.set_strikethrough(true);
            }
            if run.style.monospace {
                r.set_monospace(true);
            }
            if let Some(bg) = run.style.background_color {
                r.set_background_color(bg);
            }
            if !run.style.link_url.is_empty() {
                r.set_link_url(&run.style.link_url);
            }
            if !run.style.on_click_action.is_empty() {
                r.set_on_click_action(&run.style.on_click_action);
            }
            if run.style.semantic_tag != SemanticTag::Unspecified {
                r.set_semantic_tag(run.style.semantic_tag);
            }
            for cls in &run.style.class_selectors {
                r.class_selectors_mut().push(cls.as_str());
            }
            if run.style.decoration_style != layout_rust_proto::TextDecorationStyle::Unspecified {
                r.set_decoration_style(run.style.decoration_style);
            }
            if let Some(radius) = run.style.background_radius {
                r.set_background_radius(radius);
            }
            for (tag, value) in &run.style.font_variations {
                let mut axis = layout_rust_proto::FontVariation::new();
                axis.set_tag(tag.as_str());
                axis.set_value(*value);
                r.font_variations_mut().push(axis);
            }
            if let Some(att) = &run.style.attachment {
                let mut attachment = r.attachment_mut();
                attachment.set_url(att.url.as_str());
                attachment.width_mut().set_dp(att.width);
                attachment.height_mut().set_dp(att.height);
                attachment.set_align(att.align);
                if !att.alt.is_empty() {
                    attachment.set_alt(att.alt.as_str());
                }
            }
            for handler in &run.style.handlers {
                let key = (std::ptr::from_ref(handler.expr) as usize, handler.trigger);
                if let Some(Some(action)) = lowered.get(&key) {
                    r.actions_mut().push(action.as_view());
                }
            }
        }
        true
    }

    fn collect_static_inline_runs(
        &self,
        children: &'a [JSXChild<'a>],
        current_style: &InheritedInlineStyle<'a>,
        depth: usize,
        full_text: &mut String,
        utf16_cursor: &mut i32,
        runs: &mut Vec<PendingStyledRun<'a>>,
    ) -> bool {
        if depth > 16 {
            return false;
        }
        for child in children {
            match child {
                JSXChild::Text(t) => {
                    if let Some(s) = super::tree::jsx_text(t.value.as_str()) {
                        Self::append_inline_text_run(
                            &s,
                            current_style,
                            depth,
                            full_text,
                            utf16_cursor,
                            runs,
                        );
                    }
                }
                JSXChild::ExpressionContainer(c) => match &c.expression {
                    JSXExpression::StringLiteral(s) => {
                        Self::append_inline_text_run(
                            s.value.as_str(),
                            current_style,
                            depth,
                            full_text,
                            utf16_cursor,
                            runs,
                        );
                    }
                    JSXExpression::NumericLiteral(n) => {
                        let s = number_text(n);
                        Self::append_inline_text_run(
                            &s,
                            current_style,
                            depth,
                            full_text,
                            utf16_cursor,
                            runs,
                        );
                    }
                    JSXExpression::BooleanLiteral(b) => {
                        let s = bool_text(b.value);
                        Self::append_inline_text_run(
                            &s,
                            current_style,
                            depth,
                            full_text,
                            utf16_cursor,
                            runs,
                        );
                    }
                    JSXExpression::EmptyExpression(_) => {}
                    _ => {
                        let Some(expr) = c.expression.as_expression() else {
                            return false;
                        };
                        let static_str: Option<Cow<'a, str>> = match expr.without_parentheses() {
                            Expression::BooleanLiteral(b) => Some(bool_text(b.value)),
                            Expression::NumericLiteral(n) => Some(number_text(n)),
                            Expression::StringLiteral(s) => Some(Cow::Borrowed(s.value.as_str())),
                            Expression::Identifier(ident) => {
                                match self.bound(ident.name.as_str()) {
                                    Some(Bound { value: BoundValue::String(s), .. }) => {
                                        Some(Cow::Borrowed(s))
                                    }
                                    _ => None,
                                }
                            }
                            Expression::StaticMemberExpression(mem) => {
                                let full_path = format!(
                                    "{}.{}",
                                    match mem.object.without_parentheses() {
                                        Expression::Identifier(id) => id.name.as_str(),
                                        _ => "",
                                    },
                                    mem.property.name.as_str()
                                );
                                match self.bound(&full_path) {
                                    Some(Bound { value: BoundValue::String(s), .. }) => {
                                        Some(Cow::Borrowed(s))
                                    }
                                    _ => None,
                                }
                            }
                            _ => None,
                        };
                        let Some(s) = static_str else {
                            return false;
                        };
                        Self::append_inline_text_run(
                            &s,
                            current_style,
                            depth,
                            full_text,
                            utf16_cursor,
                            runs,
                        );
                    }
                },
                JSXChild::Fragment(frag) => {
                    if !self.collect_static_inline_runs(
                        &frag.children,
                        current_style,
                        depth,
                        full_text,
                        utf16_cursor,
                        runs,
                    ) {
                        return false;
                    }
                }
                JSXChild::Element(child_elem) => {
                    let child_tag = get_element_tag_name(&child_elem.opening_element.name);
                    if child_tag == "img" {
                        if !self.append_inline_attachment(
                            child_elem,
                            current_style,
                            full_text,
                            utf16_cursor,
                            runs,
                        ) {
                            return false;
                        }
                        continue;
                    }
                    let mut child_style = current_style.clone();
                    match child_tag {
                        "strong" => {
                            child_style.semantic_tag = SemanticTag::Strong;
                            child_style.weight = Some(700);
                        }
                        "b" => {
                            child_style.semantic_tag = SemanticTag::B;
                            child_style.weight = Some(700);
                        }
                        "em" => {
                            child_style.semantic_tag = SemanticTag::Em;
                            child_style.italic = true;
                        }
                        "i" => {
                            child_style.semantic_tag = SemanticTag::I;
                            child_style.italic = true;
                        }
                        "u" => {
                            child_style.semantic_tag = SemanticTag::U;
                            child_style.underline = "underline".to_string();
                        }
                        "ins" => {
                            child_style.semantic_tag = SemanticTag::Ins;
                            child_style.underline = "underline".to_string();
                        }
                        "s" => {
                            child_style.semantic_tag = SemanticTag::S;
                            child_style.strikethrough = true;
                        }
                        "del" => {
                            child_style.semantic_tag = SemanticTag::Del;
                            child_style.strikethrough = true;
                        }
                        "code" => {
                            child_style.semantic_tag = SemanticTag::Code;
                            child_style.monospace = true;
                        }
                        "kbd" => {
                            child_style.semantic_tag = SemanticTag::Kbd;
                            child_style.monospace = true;
                        }
                        "samp" => {
                            child_style.semantic_tag = SemanticTag::Samp;
                            child_style.monospace = true;
                        }
                        "var" => {
                            child_style.semantic_tag = SemanticTag::Var;
                            child_style.italic = true;
                        }
                        "mark" => {
                            child_style.semantic_tag = SemanticTag::Mark;
                            if child_style.background_color.is_none() {
                                child_style.background_color = Some(0xFFFEF08A_u32 as i64);
                            }
                        }
                        "small" => {
                            child_style.semantic_tag = SemanticTag::Small;
                        }
                        "sub" => {
                            child_style.semantic_tag = SemanticTag::Sub;
                        }
                        "sup" => {
                            child_style.semantic_tag = SemanticTag::Sup;
                        }
                        "q" => {
                            child_style.semantic_tag = SemanticTag::Q;
                        }
                        "span" | "Text" => {
                            if child_style.semantic_tag == SemanticTag::Unspecified {
                                child_style.semantic_tag = SemanticTag::Span;
                            }
                        }
                        _ => return false,
                    }

                    for attr in &child_elem.opening_element.attributes {
                        let JSXAttributeItem::Attribute(jsx_attr) = attr else {
                            return false;
                        };
                        let attr_name = match &jsx_attr.name {
                            JSXAttributeName::Identifier(ident) => ident.name.as_str(),
                            JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
                        };
                        match attr_name {
                            "className" | "class" => {
                                let raw_cls: Option<Cow<'a, str>> = match &jsx_attr.value {
                                    Some(JSXAttributeValue::StringLiteral(s)) => {
                                        Some(Cow::Borrowed(s.value.as_str()))
                                    }
                                    Some(JSXAttributeValue::ExpressionContainer(c)) => c
                                        .expression
                                        .as_expression()
                                        .and_then(|e| self.extract_static_expr_value(e)),
                                    _ => None,
                                };
                                let Some(cls_str) = raw_cls else {
                                    return false;
                                };
                                for tok in cls_str.split_whitespace() {
                                    if !tok.is_empty()
                                        && !child_style.class_selectors.iter().any(|c| c == tok)
                                    {
                                        child_style.class_selectors.push(tok.to_string());
                                    }
                                }
                                if child_style.class_selectors.len() >= 2 {
                                    let n = child_style.class_selectors.len();
                                    let mut compounds = Vec::new();
                                    for i in 0..n {
                                        for j in (i + 1)..n {
                                            let c1 = child_style.class_selectors[i].as_str();
                                            let c2 = child_style.class_selectors[j].as_str();
                                            if c1.starts_with("_c_") || c2.starts_with("_c_") {
                                                continue;
                                            }
                                            let mut pair = [c1, c2];
                                            pair.sort();
                                            let hash = aether_common::fnv1a_32_slices(&[
                                                pair[0].as_bytes(),
                                                b"_",
                                                pair[1].as_bytes(),
                                            ]);
                                            let compound =
                                                format!("_c_{}", base62_encode(hash as u64));
                                            if !child_style.class_selectors.contains(&compound)
                                                && !compounds.contains(&compound)
                                            {
                                                compounds.push(compound);
                                            }
                                        }
                                    }
                                    child_style.class_selectors.extend(compounds);
                                }
                            }
                            "style" => {
                                let Some(JSXAttributeValue::ExpressionContainer(c)) =
                                    &jsx_attr.value
                                else {
                                    return false;
                                };
                                let Some(style_expr) = c.expression.as_expression() else {
                                    return false;
                                };
                                let Some(entries) = self.style_branch_entries(style_expr) else {
                                    return false;
                                };
                                for (k, v) in entries {
                                    let StyleValue::Static(val_str) = v else {
                                        return false;
                                    };
                                    if !apply_inline_styled_run_kv(&mut child_style, k, &val_str) {
                                        return false;
                                    }
                                }
                            }
                            "onClick" | "onclick" | "onPress" | "onTap" | "onLongPress"
                            | "onContextMenu" => {
                                let Some(JSXAttributeValue::ExpressionContainer(c)) =
                                    &jsx_attr.value
                                else {
                                    return false;
                                };
                                let Some(expr) = c.expression.as_expression() else {
                                    return false;
                                };
                                let trigger = match attr_name {
                                    "onclick" | "onClick" => TRIGGER_CLICK,
                                    "onPress" => "onPress",
                                    "onTap" => "onTap",
                                    "onLongPress" => "onLongPress",
                                    _ => "onContextMenu",
                                };
                                child_style.handlers.retain(|h| h.trigger != trigger);
                                child_style.handlers.push(InlineHandler { trigger, expr });
                            }
                            _ => return false,
                        }
                    }

                    if !self.collect_static_inline_runs(
                        &child_elem.children,
                        &child_style,
                        depth + 1,
                        full_text,
                        utf16_cursor,
                        runs,
                    ) {
                        return false;
                    }
                }
                JSXChild::Spread(_) => return false,
            }
        }
        true
    }

    /// Appends a static `<img src alt width height style>` as a U+FFFC with
    /// an attachment run (drawn at its CSS-pixel size, 1em = 16 when unset).
    /// `false` for anything dynamic or unrepresentable.
    fn append_inline_attachment(
        &self,
        elem: &'a JSXElement<'a>,
        style: &InheritedInlineStyle<'a>,
        full_text: &mut String,
        utf16_cursor: &mut i32,
        runs: &mut Vec<PendingStyledRun<'a>>,
    ) -> bool {
        use layout_rust_proto::InlineAttachmentAlign;
        if !elem.children.is_empty() {
            return false;
        }
        let em = style.font_size.unwrap_or(16.0) as f32;
        let mut att = InlineAttachment {
            url: String::new(),
            width: em,
            height: em,
            align: InlineAttachmentAlign::Unspecified,
            alt: String::new(),
        };
        let length = |v: &str| -> Option<f32> {
            let v = v.trim();
            let raw = v.strip_suffix("px").or_else(|| v.strip_suffix("dp")).unwrap_or(v);
            raw.trim().parse::<f32>().ok().filter(|f| f.is_finite() && *f >= 0.0)
        };
        for item in &elem.opening_element.attributes {
            let JSXAttributeItem::Attribute(attr) = item else {
                return false;
            };
            let JSXAttributeName::Identifier(ident) = &attr.name else {
                return false;
            };
            let value: Option<Cow<'a, str>> = match &attr.value {
                Some(JSXAttributeValue::StringLiteral(s)) => Some(Cow::Borrowed(s.value.as_str())),
                Some(JSXAttributeValue::ExpressionContainer(c)) => match c
                    .expression
                    .as_expression()
                {
                    Some(Expression::NumericLiteral(n)) => Some(Cow::Owned(n.value.to_string())),
                    Some(e) if ident.name != "style" => self.extract_static_expr_value(e),
                    _ => None,
                },
                _ => None,
            };
            match ident.name.as_str() {
                "src" => att.url = value.map(|v| v.into_owned()).unwrap_or_default(),
                "alt" => att.alt = value.map(|v| v.into_owned()).unwrap_or_default(),
                "width" => match value.as_deref().and_then(length) {
                    Some(w) => att.width = w,
                    None => return false,
                },
                "height" => match value.as_deref().and_then(length) {
                    Some(h) => att.height = h,
                    None => return false,
                },
                "style" => {
                    let Some(JSXAttributeValue::ExpressionContainer(c)) = &attr.value else {
                        return false;
                    };
                    let Some(entries) =
                        c.expression.as_expression().and_then(|e| self.style_branch_entries(e))
                    else {
                        return false;
                    };
                    for (k, v) in entries {
                        let StyleValue::Static(v) = v else {
                            return false;
                        };
                        match k {
                            "width" => match length(&v) {
                                Some(w) => att.width = w,
                                None => return false,
                            },
                            "height" => match length(&v) {
                                Some(h) => att.height = h,
                                None => return false,
                            },
                            "verticalAlign" | "vertical-align" => {
                                att.align = match v.trim() {
                                    "baseline" => InlineAttachmentAlign::Baseline,
                                    "middle" => InlineAttachmentAlign::Center,
                                    "bottom" | "text-bottom" => InlineAttachmentAlign::Bottom,
                                    _ => return false,
                                }
                            }
                            _ => return false,
                        }
                    }
                }
                _ => return false,
            }
        }
        if att.url.trim().is_empty() {
            return false;
        }
        let start_utf16 = *utf16_cursor;
        full_text.push('\u{FFFC}');
        *utf16_cursor += 1;
        let mut run_style = style.clone();
        run_style.attachment = Some(att);
        runs.push(PendingStyledRun { start_utf16, len_utf16: 1, style: run_style });
        true
    }

    fn append_inline_text_run(
        text: &str,
        style: &InheritedInlineStyle<'a>,
        depth: usize,
        full_text: &mut String,
        utf16_cursor: &mut i32,
        runs: &mut Vec<PendingStyledRun<'a>>,
    ) {
        if text.is_empty() {
            return;
        }
        let len_utf16 = text.encode_utf16().count() as i32;
        if len_utf16 <= 0 {
            return;
        }
        let start_utf16 = *utf16_cursor;
        full_text.push_str(text);
        *utf16_cursor += len_utf16;

        if depth > 0 && style.has_any_styling() {
            if let Some(last) = runs.last_mut() {
                if last.style.attachment.is_none()
                    && last.start_utf16 + last.len_utf16 == start_utf16
                    && &last.style == style
                {
                    last.len_utf16 += len_utf16;
                    return;
                }
            }
            runs.push(PendingStyledRun { start_utf16, len_utf16, style: style.clone() });
        }
    }
}

/// An inline element's event handler, inherited by every run inside it.
#[derive(Clone, Copy)]
struct InlineHandler<'a> {
    trigger: &'static str,
    expr: &'a Expression<'a>,
}

impl PartialEq for InlineHandler<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.trigger == other.trigger && std::ptr::eq(self.expr, other.expr)
    }
}

/// A static inline `<img>`.
#[derive(Clone, PartialEq)]
struct InlineAttachment {
    url: String,
    width: f32,
    height: f32,
    align: layout_rust_proto::InlineAttachmentAlign,
    alt: String,
}

#[derive(Clone, Default, PartialEq)]
struct InheritedInlineStyle<'a> {
    font_size: Option<f64>,
    font_color: Option<i64>,
    italic: bool,
    weight: Option<i32>,
    underline: String,
    strikethrough: bool,
    monospace: bool,
    background_color: Option<i64>,
    link_url: String,
    on_click_action: String,
    semantic_tag: SemanticTag,
    class_selectors: Vec<String>,
    decoration_style: layout_rust_proto::TextDecorationStyle,
    background_radius: Option<f32>,
    font_variations: Vec<(String, f32)>,
    handlers: Vec<InlineHandler<'a>>,
    attachment: Option<InlineAttachment>,
}

impl InheritedInlineStyle<'_> {
    fn has_any_styling(&self) -> bool {
        self.font_size.is_some()
            || self.font_color.is_some()
            || self.italic
            || self.weight.is_some()
            || !self.underline.is_empty()
            || self.strikethrough
            || self.monospace
            || self.background_color.is_some()
            || !self.link_url.is_empty()
            || !self.on_click_action.is_empty()
            || self.semantic_tag != SemanticTag::Unspecified
            || !self.class_selectors.is_empty()
            || self.decoration_style != layout_rust_proto::TextDecorationStyle::Unspecified
            || self.background_radius.is_some()
            || !self.font_variations.is_empty()
            || !self.handlers.is_empty()
            || self.attachment.is_some()
    }
}

#[derive(Clone)]
struct PendingStyledRun<'a> {
    start_utf16: i32,
    len_utf16: i32,
    style: InheritedInlineStyle<'a>,
}

fn apply_inline_styled_run_kv(
    style: &mut InheritedInlineStyle<'_>,
    key: &str,
    val_str: &str,
) -> bool {
    let v = val_str.trim();
    match key {
        "color" | "textColor" | "fontColor" => {
            let Some(argb) = parse_static_argb_color(v) else {
                return false;
            };
            style.font_color = Some(argb);
            true
        }
        "backgroundColor" | "background" => {
            let Some(argb) = parse_static_argb_color(v) else {
                return false;
            };
            style.background_color = Some(argb);
            true
        }
        "fontSize" | "font-size" => {
            let raw = v
                .strip_suffix("px")
                .or_else(|| v.strip_suffix("dp"))
                .or_else(|| v.strip_suffix("sp"))
                .unwrap_or(v)
                .trim();
            let Ok(sz) = raw.parse::<f64>() else {
                return false;
            };
            if sz <= 0.0 || !sz.is_finite() {
                return false;
            }
            style.font_size = Some(sz);
            true
        }
        "fontWeight" | "font-weight" => {
            let w = match v.to_ascii_lowercase().as_str() {
                "bold" | "bolder" => Some(700),
                "normal" => Some(400),
                "lighter" => Some(300),
                other => other.parse::<i32>().ok().filter(|w| (1..=1000).contains(w)),
            };
            let Some(w) = w else {
                return false;
            };
            style.weight = Some(w);
            true
        }
        "fontStyle" | "font-style" => match v.to_ascii_lowercase().as_str() {
            "italic" | "oblique" => {
                style.italic = true;
                true
            }
            "normal" => {
                style.italic = false;
                true
            }
            _ => false,
        },
        "textDecorationStyle" | "text-decoration-style" => {
            match aether_style_kv::parse_text_decoration_style(v) {
                Some(line) => {
                    style.decoration_style = line;
                    true
                }
                None => false,
            }
        }
        "borderRadius" | "border-radius" => {
            let raw = v.strip_suffix("px").or_else(|| v.strip_suffix("dp")).unwrap_or(v).trim();
            match raw.parse::<f32>() {
                Ok(r) if r.is_finite() && r >= 0.0 => {
                    style.background_radius = Some(r);
                    true
                }
                _ => false,
            }
        }
        "fontVariationSettings" | "font-variation-settings" => {
            match aether_style_kv::parse_font_variation_settings(v) {
                Some(axes) => {
                    style.font_variations = axes;
                    true
                }
                None => false,
            }
        }
        "textDecoration" | "textDecorationLine" | "text-decoration" | "text-decoration-line" => {
            let lower = v.to_ascii_lowercase();
            let mut matched = false;
            if let Some(line) = lower
                .split_ascii_whitespace()
                .find_map(aether_style_kv::parse_text_decoration_style)
            {
                style.decoration_style = line;
            }
            if lower.contains("underline") {
                style.underline = "underline".to_string();
                matched = true;
            }
            if lower.contains("line-through") {
                style.strikethrough = true;
                matched = true;
            }
            if lower == "none" {
                style.underline.clear();
                style.strikethrough = false;
                matched = true;
            }
            matched
        }
        "fontFamily" | "font-family" => {
            let lower = v.to_ascii_lowercase();
            if lower.contains("mono") || lower.contains("courier") || lower.contains("consolas") {
                style.monospace = true;
                true
            } else {
                false
            }
        }
        _ => false,
    }
}

fn parse_static_argb_color(s: &str) -> Option<i64> {
    let trimmed = s.trim();
    if let Some(hex) = trimmed.strip_prefix('#') {
        return match hex.len() {
            3 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()?;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()?;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()?;
                let r = (r << 4) | r;
                let g = (g << 4) | g;
                let b = (b << 4) | b;
                Some(((0xFFu32 << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)) as i64)
            }
            6 => {
                let rgb = u32::from_str_radix(hex, 16).ok()?;
                Some(((0xFFu32 << 24) | rgb) as i64)
            }
            8 => {
                let rgba = u32::from_str_radix(hex, 16).ok()?;
                let r = (rgba >> 24) & 0xFF;
                let g = (rgba >> 16) & 0xFF;
                let b = (rgba >> 8) & 0xFF;
                let a = rgba & 0xFF;
                Some(((a << 24) | (r << 16) | (g << 8) | b) as i64)
            }
            _ => None,
        };
    }
    None
}

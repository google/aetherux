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

//! `StyleIntent`: everything that styles one node, as the compilers authored it.

use std::collections::BTreeSet;

use layout_rust_proto::{
    AnimationConfig, LayoutStyle, NodeType, ProgressStyle, SemanticTag, UINodeView,
};

/// Semantic state flags that select `:disabled` / `:checked` / `:selected` / `:invalid` rules.
/// Step 1 takes their compiled values as constants; bound flags become `StyleSwitch` inputs later.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SemanticFlags {
    pub disabled: bool,
    pub checked: bool,
    pub selected: bool,
    pub invalid: bool,
}

/// The style inputs of one node.
#[derive(Clone, Debug)]
pub struct StyleIntent {
    pub node_id: String,
    pub node_type: NodeType,
    pub semantic_tag: SemanticTag,
    pub progress_style: ProgressStyle,
    /// `className="a b"` / `Modifier.className`, without leading dots, in authored order.
    pub static_classes: Vec<String>,
    /// The node has a `class_expr`. Its classes are not enumerated until `StyleSwitch` lands, so
    /// the linker resolves only the static classes and notes the gap.
    pub has_dynamic_classes: bool,
    pub flags: SemanticFlags,
    /// `style={{…}}` after `style_kv`.
    pub inline: Option<LayoutStyle>,
    /// `hoverStyle`.
    pub inline_hover: Option<LayoutStyle>,
    /// `activeStyle` / `pressedStyle`.
    pub inline_pressed: Option<LayoutStyle>,
    /// An explicit `animation`, which wins over any class animation.
    pub animation: Option<AnimationConfig>,
    /// The media queries (`StyleClass.media`) that hold: rules inside other `@media` blocks do
    /// not match. Empty for a compiled node; the linker sets it per `StyleSwitch` case
    /// ([`crate::media`]).
    pub active_media: BTreeSet<String>,
}

impl StyleIntent {
    /// Adapts a compiled `UINode` (today's compiler output) into an intent. Children are not
    /// visited; see [`crate::link_screen`].
    pub fn from_ui_node(node: UINodeView<'_>) -> Self {
        let static_classes = node
            .class_selectors()
            .iter()
            .filter_map(|s| {
                let s = s.to_str().unwrap_or_default();
                let s = s.strip_prefix('.').unwrap_or(s);
                (!s.is_empty()).then(|| s.to_string())
            })
            .collect();
        let inline_hover = (node.has_hover_style() && node.hover_style().has_layout_style())
            .then(|| node.hover_style().layout_style().to_owned());
        let inline_pressed = (node.has_active_style() && node.active_style().has_layout_style())
            .then(|| node.active_style().layout_style().to_owned());
        let semantic_tag = if node.semantic_tag() == SemanticTag::Unspecified
            && node.r#type() == NodeType::Input
            && node.input_multiline()
        {
            SemanticTag::Textarea
        } else {
            node.semantic_tag()
        };
        Self {
            node_id: node.id().to_str().unwrap_or_default().to_string(),
            node_type: node.r#type(),
            semantic_tag,
            progress_style: node.progress_style(),
            static_classes,
            has_dynamic_classes: node.has_class_expr(),
            flags: SemanticFlags {
                disabled: node.disabled() || node.a11y_disabled(),
                checked: node.checked() || node.a11y_checked(),
                selected: node.is_selected() || node.a11y_selected(),
                invalid: node.a11y_invalid(),
            },
            inline: node.has_layout_style().then(|| node.layout_style().to_owned()),
            inline_hover,
            inline_pressed,
            animation: node.has_animation().then(|| node.animation().to_owned()),
            active_media: BTreeSet::new(),
        }
    }

    /// Adds the classes the web renderer derives from typed fields, so the native cascade matches
    /// the rules a browser applies: a sized control's size class (`ae-button-sm` for a button
    /// with `size: SM`, [`crate::builtin`]). Without it the `button` tag rule's `height: 40px`
    /// wins on Android and iOS, while on web `.ae-button-sm` (a class, so more specific) makes
    /// the button 32px. A size bound to state adds no static class: its `class=` bindings
    /// ([`crate::builtin::add_size_class_bindings`]) select the class at runtime. The variant
    /// classes are left out: their colours are the native builders' own. A form control also gets
    /// the base class web always gives it (`ae-input`, [`crate::builtin::base_class`]), whose rules
    /// size its box.
    pub fn with_builtin_classes(mut self, node: UINodeView<'_>) -> Self {
        if let Some(base) = crate::builtin::base_class(node) {
            if !self.static_classes.iter().any(|c| c == base) {
                self.static_classes.push(base.to_string());
            }
        }
        if crate::builtin::has_size_binding(node) {
            return self;
        }
        let Some(prefix) = crate::builtin::size_class_prefix(node) else { return self };
        let Some(suffix) = crate::builtin::size_suffix(node.size()) else { return self };
        let class = format!("{prefix}-{suffix}");
        if !self.static_classes.contains(&class) {
            self.static_classes.push(class);
        }
        self
    }

    /// The HTML tag the node renders as, for tag selectors: the explicit semantic tag, else the
    /// tag its node type always renders as on web.
    pub fn tag_name(&self) -> Option<&'static str> {
        let tag = i32::from(self.semantic_tag);
        if tag > 0 {
            return SEMANTIC_TAG_NAMES.get(tag as usize).copied().filter(|t| !t.is_empty());
        }
        match self.node_type {
            NodeType::Button => Some("button"),
            NodeType::Image => Some("img"),
            NodeType::Input | NodeType::DatePicker => Some("input"),
            NodeType::Picker => Some("select"),
            NodeType::Video => Some("video"),
            NodeType::Canvas => Some("canvas"),
            NodeType::Svg => Some("svg"),
            NodeType::Dialog => Some("dialog"),
            NodeType::Progress if self.progress_style != ProgressStyle::Circular => {
                Some("progress")
            }
            _ => None,
        }
    }
}

/// Whether a node of type `node_type` lays out as a `STACK`: `STACK` itself and the built-ins
/// that lay out as one (`APP_BAR`, `DIALOG_ACTIONS`). Mirrors
/// `aether_render_flags::is_stack_layout` (this crate does not depend on the core).
#[inline]
pub fn is_stack_layout(node_type: NodeType) -> bool {
    matches!(node_type, NodeType::Stack | NodeType::AppBar | NodeType::DialogActions)
}

/// `SemanticTag` values (`layout.proto`) to tag names, indexed by enum value.
const SEMANTIC_TAG_NAMES: [&str; 110] = [
    "",
    "div",
    "main",
    "header",
    "footer",
    "nav",
    "section",
    "article",
    "aside",
    "address",
    "hgroup",
    "search",
    "form",
    "fieldset",
    "legend",
    "span",
    "p",
    "blockquote",
    "pre",
    "code",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "strong",
    "b",
    "em",
    "i",
    "u",
    "s",
    "del",
    "ins",
    "small",
    "mark",
    "kbd",
    "samp",
    "var",
    "abbr",
    "cite",
    "dfn",
    "time",
    "data",
    "sub",
    "sup",
    "q",
    "wbr",
    "bdi",
    "bdo",
    "ruby",
    "rt",
    "rp",
    "br",
    "hr",
    "ul",
    "ol",
    "li",
    "dl",
    "dt",
    "dd",
    "dialog",
    "details",
    "summary",
    "progress",
    "meter",
    "output",
    "label",
    "datalist",
    "optgroup",
    "option",
    "textarea",
    "select",
    "table",
    "thead",
    "tbody",
    "tfoot",
    "tr",
    "th",
    "td",
    "caption",
    "colgroup",
    "col",
    "a",
    "img",
    "video",
    "audio",
    "iframe",
    "canvas",
    "figure",
    "figcaption",
    "menu",
    "picture",
    "source",
    "math",
    "template",
    "slot",
    "html",
    "head",
    "body",
    "title",
    "style",
    "button",
    "input",
    "track",
    "map",
    "area",
    "embed",
    "object",
    "param",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semantic_tag_names_follow_the_proto_numbering() {
        assert_eq!(SEMANTIC_TAG_NAMES[20], "h1");
        assert_eq!(SEMANTIC_TAG_NAMES[57], "li");
        assert_eq!(SEMANTIC_TAG_NAMES[83], "a");
        assert_eq!(SEMANTIC_TAG_NAMES[102], "button");
        assert_eq!(SEMANTIC_TAG_NAMES[109], "param");
        assert_eq!(i32::from(SemanticTag::H1), 20);
        assert_eq!(i32::from(SemanticTag::Button), 102);
        assert_eq!(i32::from(SemanticTag::Param), 109);
    }

    #[test]
    fn tag_name_maps_picker_to_select_and_multiline_input_to_textarea() {
        use layout_rust_proto::UINode;
        use protobuf::AsView as _;

        let mut picker = UINode::new();
        picker.set_type(NodeType::Picker);
        assert_eq!(StyleIntent::from_ui_node(picker.as_view()).tag_name(), Some("select"));

        let mut single_line = UINode::new();
        single_line.set_type(NodeType::Input);
        assert_eq!(StyleIntent::from_ui_node(single_line.as_view()).tag_name(), Some("input"));

        let mut multiline = UINode::new();
        multiline.set_type(NodeType::Input);
        multiline.set_input_multiline(true);
        assert_eq!(StyleIntent::from_ui_node(multiline.as_view()).tag_name(), Some("textarea"));

        let mut linear_progress = UINode::new();
        linear_progress.set_type(NodeType::Progress);
        assert_eq!(
            StyleIntent::from_ui_node(linear_progress.as_view()).tag_name(),
            Some("progress")
        );

        let mut circular_progress = UINode::new();
        circular_progress.set_type(NodeType::Progress);
        circular_progress.set_progress_style(ProgressStyle::Circular);
        assert_eq!(StyleIntent::from_ui_node(circular_progress.as_view()).tag_name(), None);
    }

    #[test]
    fn a_sized_button_gets_the_size_class_web_gives_it() {
        use layout_rust_proto::UINode;
        use protobuf::AsView as _;

        let mut button = UINode::new();
        button.set_type(NodeType::Button);
        button.set_size(layout_rust_proto::ComponentSize::Sm);
        button.class_selectors_mut().push("tutorial-nav-pill".to_string());
        let intent =
            StyleIntent::from_ui_node(button.as_view()).with_builtin_classes(button.as_view());
        assert_eq!(intent.static_classes, ["tutorial-nav-pill", "ae-button-sm"]);

        // A chip keeps its own size classes; an unsized button and other node types get none.
        button.class_selectors_mut().push("ae-chip".to_string());
        let chip =
            StyleIntent::from_ui_node(button.as_view()).with_builtin_classes(button.as_view());
        assert!(!chip.static_classes.iter().any(|c| c.starts_with("ae-button-")));
        let mut plain = UINode::new();
        plain.set_type(NodeType::Button);
        let plain_intent =
            StyleIntent::from_ui_node(plain.as_view()).with_builtin_classes(plain.as_view());
        assert!(plain_intent.static_classes.is_empty());
        let mut text = UINode::new();
        text.set_type(NodeType::Text);
        text.set_size(layout_rust_proto::ComponentSize::Sm);
        let text_intent =
            StyleIntent::from_ui_node(text.as_view()).with_builtin_classes(text.as_view());
        assert!(text_intent.static_classes.is_empty());
    }

    #[test]
    fn a_form_control_gets_the_base_class_web_gives_it() {
        use layout_rust_proto::UINode;
        use protobuf::AsView as _;

        let classes = |ty: NodeType, size: layout_rust_proto::ComponentSize, authored: &[&str]| {
            let mut n = UINode::new();
            n.set_type(ty);
            n.set_size(size);
            for c in authored {
                n.class_selectors_mut().push(c.to_string());
            }
            StyleIntent::from_ui_node(n.as_view()).with_builtin_classes(n.as_view()).static_classes
        };
        let unsized_ = layout_rust_proto::ComponentSize::Unspecified;
        assert_eq!(classes(NodeType::Input, unsized_, &[]), ["ae-input"]);
        assert_eq!(classes(NodeType::DatePicker, unsized_, &[]), ["ae-input"]);
        assert_eq!(classes(NodeType::Picker, unsized_, &[]), ["ae-select"]);
        // The size class follows the base class, as in web's `class="ae-input ae-input-sm"`.
        assert_eq!(
            classes(NodeType::Input, layout_rust_proto::ComponentSize::Sm, &["field"]),
            ["field", "ae-input", "ae-input-sm"]
        );
        // An authored base class is not repeated.
        assert_eq!(classes(NodeType::Input, unsized_, &["ae-input"]), ["ae-input"]);
        assert!(classes(NodeType::Button, unsized_, &[]).is_empty());
        // A textarea is a 44px field unless `rows` sizes it.
        let mut textarea = UINode::new();
        textarea.set_type(NodeType::Input);
        textarea.set_input_multiline(true);
        let textarea_intent =
            StyleIntent::from_ui_node(textarea.as_view()).with_builtin_classes(textarea.as_view());
        assert_eq!(textarea_intent.static_classes, ["ae-input"]);
        textarea.set_visible_line_count(4);
        let rows_intent =
            StyleIntent::from_ui_node(textarea.as_view()).with_builtin_classes(textarea.as_view());
        assert!(rows_intent.static_classes.is_empty());
    }
}

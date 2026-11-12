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

//! The dirty phases of a bound attribute (Aether v2 step 2: compile-time binding metadata).
//!
//! A `StateBinding` writes one attribute of its node when its value changes. Which renderer
//! passes that write can invalidate depends only on the attribute and the node type, both known
//! when the screen is linked, so the style linker stamps the answer into `StateBinding.phases`
//! and the core never has to diff a re-evaluated node against its old self to find out.
//!
//! The table is deliberately conservative: an attribute it does not know is `None` (the core
//! then reports every phase), and anything that can move, resize, add or remove content reports
//! every phase.

use crate::{STYLE_PHASE_LAYOUT, STYLE_PHASE_PAINT, STYLE_PHASE_TEXT};
use layout_rust_proto::{BindingField, NodeType, StateBindingView};

/// Every renderer pass.
pub const BINDING_PHASES_ALL: u8 = STYLE_PHASE_LAYOUT | STYLE_PHASE_TEXT | STYLE_PHASE_PAINT;

/// The `STYLE_PHASE_*` passes a change to a typed [`BindingField`] on a `node_type` node can
/// invalidate, beyond what the core diffs itself; `None` when unknown.
pub fn binding_phases_for_field(node_type: NodeType, field: BindingField) -> Option<u8> {
    const LT: u8 = STYLE_PHASE_LAYOUT | STYLE_PHASE_TEXT;
    match field {
        BindingField::ClassSelectors => return Some(0),
        BindingField::A11YLabel
        | BindingField::A11YHint
        | BindingField::A11YRole
        | BindingField::A11YHeadingLevel
        | BindingField::A11YExpanded
        | BindingField::A11YHidden
        | BindingField::A11YIsContainer
        | BindingField::A11YChecked
        | BindingField::A11YSelected
        | BindingField::A11YDisabled
        | BindingField::A11YReadonly
        | BindingField::A11YRequired
        | BindingField::A11YInvalid
        | BindingField::A11YPressed
        | BindingField::A11YBusy
        | BindingField::A11YModal
        | BindingField::A11YValueMin
        | BindingField::A11YValueMax
        | BindingField::A11YValueNow
        | BindingField::A11YValueText
        | BindingField::A11YControls
        | BindingField::A11YLabelledBy
        | BindingField::A11YCurrent
        | BindingField::A11YActivationPointX
        | BindingField::A11YActivationPointY
        | BindingField::A11YLive
        | BindingField::ImageAlt
        | BindingField::Checked
        | BindingField::IsSelected
        | BindingField::Disabled
        | BindingField::TabIndex => return Some(STYLE_PHASE_PAINT),
        BindingField::ConditionalRender
        | BindingField::Hidden
        | BindingField::DetailsOpen
        | BindingField::DialogVisibleKey
        | BindingField::Url
        | BindingField::Dir
        | BindingField::Lang
        | BindingField::Variant
        | BindingField::Size => return Some(BINDING_PHASES_ALL),
        _ => {}
    }
    if matches!(
        node_type,
        NodeType::Custom | NodeType::Audio | NodeType::Icon | NodeType::SegmentedControl
    ) {
        return None;
    }
    match field {
        BindingField::Value if is_fixed_size_control(node_type) => Some(STYLE_PHASE_PAINT),
        BindingField::Value | BindingField::InputPlaceholder => Some(LT),
        _ => None,
    }
}

/// The `STYLE_PHASE_*` passes a change to `binding` on a `node_type` node can invalidate.
pub fn binding_phases_for_binding(
    node_type: NodeType,
    binding: StateBindingView<'_>,
) -> Option<u8> {
    let f = binding.field();
    if f != BindingField::Unspecified {
        return binding_phases_for_field(node_type, f);
    }
    binding_phases(node_type, binding.key().to_str().unwrap_or(""))
}

/// The `STYLE_PHASE_*` passes a change to the attribute `key` of a `node_type` node can
/// invalidate, beyond what the core diffs itself; `None` when unknown.
///
/// - A class list (`class`, `className`, `classSelectors`, `class=<name>` toggles, including the
///   linker's synthetic style inputs) is `0`: its only effect is the node's style set, whose facet
///   diff the core computes from the style table.
/// - Accessibility, `data-*`, event-handler and checked / selected / disabled state attributes are
///   paint-only: they never change a node's size. A state change that restyles the node does so
///   through its `StyleSwitch`, which the set diff covers.
/// - The value of a slider, progress indicator, switch, checkbox or radio button is paint-only: the
///   control keeps its size.
/// - Text content (`value`, `text`, `label`, `placeholder`) of a built-in node is text plus layout:
///   new text can change its measured size.
/// - Structural attributes (render conditions, visibility, identity, sources, direction, language)
///   are every phase.
pub fn binding_phases(node_type: NodeType, key: &str) -> Option<u8> {
    const LT: u8 = STYLE_PHASE_LAYOUT | STYLE_PHASE_TEXT;
    if matches!(key, "class" | "className" | "classSelectors") || key.starts_with("class=") {
        return Some(0);
    }
    if is_paint_only_attribute(key) {
        return Some(STYLE_PHASE_PAINT);
    }
    match key {
        "conditional_render" | "visible" | "hidden" | "open" | "key" | "id" | "src" | "url"
        | "href" | "dir" | "layoutDirection" | "layout_direction" | "lang" | "languageTag"
        | "language_tag" => return Some(BINDING_PHASES_ALL),
        _ => {}
    }
    // A component's props mean whatever the component makes of them, as do those of the built-in
    // components that render through their own widget.
    if matches!(
        node_type,
        NodeType::Custom | NodeType::Audio | NodeType::Icon | NodeType::SegmentedControl
    ) {
        return None;
    }
    match key {
        "value" if is_fixed_size_control(node_type) => Some(STYLE_PHASE_PAINT),
        "value" | "text" | "label" | "placeholder" => Some(LT),
        _ => None,
    }
}

fn is_paint_only_attribute(key: &str) -> bool {
    if key.starts_with("aria-")
        || key.starts_with("data-")
        || key.starts_with("on-")
        || key.starts_with("a11y")
        || key.starts_with("gestureOn")
    {
        return true;
    }
    // `ariaChecked`, `onTap`, ...: a lowercase prefix followed by an uppercase letter.
    let camel = |prefix: &str| {
        key.strip_prefix(prefix)
            .and_then(|rest| rest.chars().next())
            .is_some_and(char::is_uppercase)
    };
    if camel("aria") || camel("on") {
        return true;
    }
    matches!(
        key,
        "role"
            | "alt"
            | "checked"
            | "isChecked"
            | "selected"
            | "isSelected"
            | "disabled"
            | "isDisabled"
            | "tabindex"
            | "tabIndex"
            | "scrollOnEndReached"
    )
}

fn is_fixed_size_control(node_type: NodeType) -> bool {
    matches!(
        node_type,
        NodeType::Slider
            | NodeType::Progress
            | NodeType::Switch
            | NodeType::Checkbox
            | NodeType::RadioButton
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn class_lists_cost_only_their_set_diff() {
        for key in ["class", "className", "classSelectors", "class=active", "class=__ae_v0"] {
            assert_eq!(binding_phases(NodeType::Box, key), Some(0), "{key}");
        }
    }

    #[test]
    fn semantic_and_handler_attributes_are_paint_only() {
        for key in [
            "aria-selected",
            "ariaChecked",
            "a11yLabel",
            "data-severity",
            "onTap",
            "on-change",
            "gestureOnLongPress",
            "checked",
            "disabled",
            "alt",
        ] {
            assert_eq!(binding_phases(NodeType::Box, key), Some(STYLE_PHASE_PAINT), "{key}");
        }
        // Not a handler: `on` is not followed by an uppercase letter.
        assert_eq!(binding_phases(NodeType::Box, "once"), None);
    }

    #[test]
    fn value_depends_on_the_node_type() {
        assert_eq!(binding_phases(NodeType::Slider, "value"), Some(STYLE_PHASE_PAINT));
        assert_eq!(binding_phases(NodeType::Progress, "value"), Some(STYLE_PHASE_PAINT));
        assert_eq!(
            binding_phases(NodeType::Text, "value"),
            Some(STYLE_PHASE_LAYOUT | STYLE_PHASE_TEXT)
        );
        assert_eq!(
            binding_phases(NodeType::Input, "placeholder"),
            Some(STYLE_PHASE_LAYOUT | STYLE_PHASE_TEXT)
        );
        assert_eq!(binding_phases(NodeType::Custom, "value"), None);
        assert_eq!(binding_phases(NodeType::Custom, "title"), None);
        for t in [NodeType::Audio, NodeType::Icon, NodeType::SegmentedControl] {
            assert_eq!(binding_phases(t, "value"), None, "{t:?}");
            assert_eq!(binding_phases(t, "label"), None, "{t:?}");
        }
    }

    #[test]
    fn structure_is_every_phase_and_unknown_is_none() {
        for key in ["conditional_render", "visible", "open", "src", "id", "dir"] {
            assert_eq!(binding_phases(NodeType::Custom, key), Some(BINDING_PHASES_ALL), "{key}");
        }
        assert_eq!(binding_phases(NodeType::Box, "__ae_rich_runs"), None);
        assert_eq!(binding_phases(NodeType::Box, "title"), None);
    }
}

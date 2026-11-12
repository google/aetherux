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

//! Lowering of the attribute maps fixture hosts build nodes from (`{"padding": "8px", "value":
//! "Hi"}`) into a node's static `layout_style`.
//!
//! Not a styling path of the shipped client: a client styles nodes only through the linked style
//! table. A test host lowers a fixture's attributes here, links the node, and mounts the result,
//! so what it exercises is the linked path production clients run.

use std::collections::HashMap;

/// The attribute spellings of a node's test id.
pub fn is_test_id_attr(key: &str) -> bool {
    matches!(key, "data-testid" | "data-test" | "testID" | "testId")
}

/// The static style of a node built from an attribute map by a fixture host (the core's
/// `create_proto_node` / `UIViewportState::apply_patch_instruction`, and test hosts through
/// their dev tooling): every attribute that is not one of the node keys the core's
/// `apply_attributes_to_proto_node` reads is parsed as a style key into `layout_style`
/// ([`crate::apply_layout_style_kv`]), with what has no typed field
/// kept in `css_passthrough` and a value no typed field takes as a component prop.
///
/// Static only. A reactive attribute (an evaluated state binding) never writes the node's style:
/// bound style properties are typed `StyleOverride`s (`UIViewportState::apply_style_overrides`).
pub fn apply_static_style_attributes(
    mut proto_node: layout_rust_proto::UINodeMut<'_>,
    attributes: &HashMap<String, String>,
) {
    const NON_STYLE_NODE_KEYS: &[&str] = &[
        "value",
        "text",
        "textValue",
        "custom_type",
        "customType",
        "url",
        "src",
        "href",
        "placeholder",
        "inputPlaceholder",
        "stateKey",
        "inputStateKey",
        "state_key",
        "state-key",
        "syncTrigger",
        "inputSyncTrigger",
        "sync_trigger",
        "sync-trigger",
        "syncDebounceMs",
        "inputSyncDebounceMs",
        "type",
        "inputType",
        "multiline",
        "inputMultiline",
        "checked",
        "disabled",
        "readOnly",
        "readonly",
        "autoFocus",
        "autofocus",
        "min",
        "max",
        "step",
        "progress",
        "progressValue",
        "html",
        "htmlSource",
        "sourceHTML",
        "srcdoc",
        "alt",
        "imageAlt",
        "aspectScale",
        "imageAspectScale",
        "objectFit",
        "object-fit",
        "srcset",
        "srcSet",
        "imageSrcset",
        "sizes",
        "imageSizes",
        "poster",
        "mediaPoster",
        "title",
        "nodeTitle",
        "scrollOnEndReached",
        "scrollIsLoadingKey",
        "scrollVirtualized",
        "virtualized",
        "virtual",
        "scrollEndReachedThreshold",
        "endReachedThreshold",
        "visibleKey",
        "dialogVisibleKey",
        "drawerVisibleKey",
        "drawerDirection",
        "gestureDragXKey",
        "gestureDragYKey",
        "gestureOnDoubleTap",
        "onDoubleTap",
        "gestureOnLongPress",
        "onLongPress",
        "animationCurve",
        "animation-curve",
        "animationDurationMs",
        "animation-duration",
        "animationTriggerStateKey",
        "animation_trigger_state_key",
        "animation-trigger-state-key",
        "animationTriggerKey",
        "trigger_state_key",
        "trackingId",
        "ve",
        "draggable",
        "cameraFacing",
        "camera_facing",
        "camera-facing",
        "facing",
        "a11yLabel",
        "a11y-label",
        "aria-label",
        "a11y_label",
        "accessibilityLabel",
        "a11yHint",
        "a11y-hint",
        "aria-describedby",
        "aria-description",
        "a11y_hint",
        "accessibilityHint",
        "node_title",
        "input_placeholder",
        "image_alt",
        "a11yRole",
        "a11y-role",
        "role",
        "a11yHeadingLevel",
        "headingLevel",
        "a11yExpanded",
        "aria-expanded",
        "a11yHidden",
        "aria-hidden",
        "a11yIsContainer",
        "a11y_is_container",
        "a11y-is-container",
        "aria-checked",
        "ariaChecked",
        "aria-selected",
        "ariaSelected",
        "aria-disabled",
        "ariaDisabled",
        "aria-readonly",
        "ariaReadOnly",
        "aria-required",
        "ariaRequired",
        "aria-invalid",
        "ariaInvalid",
        "aria-pressed",
        "ariaPressed",
        "aria-busy",
        "ariaBusy",
        "aria-modal",
        "ariaModal",
        "aria-valuemin",
        "ariaValueMin",
        "aria-valuemax",
        "ariaValueMax",
        "aria-valuenow",
        "ariaValueNow",
        "aria-valuetext",
        "ariaValueText",
        "aria-controls",
        "ariaControls",
        "aria-labelledby",
        "ariaLabelledBy",
        "aria-current",
        "ariaCurrent",
        "hidden",
        "conditional_render",
        "inert",
        "name",
        "formFieldName",
        "form",
        "formId",
        "start",
        "reversed",
        "open",
        "detailsOpen",
        "for",
        "htmlFor",
        "labelsNodeId",
        "minlength",
        "minLength",
        "maxlength",
        "maxLength",
        "inputmode",
        "inputMode",
        "enterkeyhint",
        "enterKeyHint",
        "autocorrect",
        "autoCorrect",
        "tabindex",
        "tabIndex",
        "contenteditable",
        "contentEditable",
        "selected",
        "isSelected",
        "list",
        "datalistId",
        "popover",
        "popovertarget",
        "popoverTarget",
        "popovertargetaction",
        "popoverTargetAction",
        "classSelectors",
        "class",
        "className",
        "lang",
        "languageTag",
        "language_tag",
        "dir",
        "layoutDirection",
        "layout_direction",
        "onTap",
        "on-tap",
        "onPress",
        "onClick",
        "onAppear",
        "on-appear",
        "onChange",
        "on-change",
        "onSubmit",
        "on-submit",
        "onDragStart",
        "onDragEnd",
        "onDrop",
        "onEndReached",
    ];
    const WEB_ONLY_CUSTOM_STYLE_KEYS: &[&str] = &[
        "zIndex",
        "z-index",
        "backdropFilter",
        "backdrop-filter",
        "clipBounds",
        "clip-bounds",
        "tintColor",
        "tint-color",
        "thickness",
        "listStyle",
        "list-style",
        "text-style-runs",
        "textStyleRuns",
        "contentMode",
        "image-content-mode",
        "columns",
    ];
    const RESERVED_WORDS: &[&str] = &[
        "key",
        "ref",
        "children",
        "dangerouslySetInnerHTML",
        "suppressContentEditableWarning",
        "suppressHydrationWarning",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "debugger",
        "default",
        "delete",
        "do",
        "else",
        "enum",
        "export",
        "extends",
        "false",
        "finally",
        "for",
        "function",
        "if",
        "implements",
        "import",
        "in",
        "instanceof",
        "interface",
        "let",
        "new",
        "null",
        "package",
        "private",
        "protected",
        "public",
        "return",
        "static",
        "super",
        "switch",
        "this",
        "throw",
        "true",
        "try",
        "typeof",
        "var",
        "void",
        "while",
        "with",
        "yield",
    ];

    fn style_key_precedence(key: &str) -> u8 {
        match key {
            "padding" | "paddingAll" | "margin" | "marginAll" | "border" | "borderRadius"
            | "border-radius" | "cornerRadius" | "outline" | "inset" | "overflow" | "flex" => 0,
            "paddingHorizontal"
            | "paddingVertical"
            | "paddingInline"
            | "paddingBlock"
            | "marginHorizontal"
            | "marginVertical"
            | "marginInline"
            | "marginBlock"
            | "insetInline"
            | "insetBlock"
            | "borderTop"
            | "border-top"
            | "borderBottom"
            | "border-bottom"
            | "borderLeft"
            | "border-left"
            | "borderRight"
            | "border-right"
            | "borderInlineStart"
            | "border-inline-start"
            | "borderStart"
            | "border-start"
            | "borderInlineEnd"
            | "border-inline-end"
            | "borderEnd"
            | "border-end" => 1,
            _ => 2,
        }
    }

    let mut sorted_attrs: Vec<(&String, &String)> = attributes.iter().collect();
    sorted_attrs.sort_by(|(a, _), (b, _)| {
        style_key_precedence(a.as_str())
            .cmp(&style_key_precedence(b.as_str()))
            .then_with(|| a.cmp(b))
    });

    for (k, v) in sorted_attrs {
        if k.starts_with(crate::ATTR_STYLE_OVERRIDE_PREFIX)
            || is_test_id_attr(k)
            || k.starts_with("data-")
            || NON_STYLE_NODE_KEYS.contains(&k.as_str())
        {
            continue;
        }
        let outcome = crate::apply_layout_style_kv(
            proto_node.layout_style_mut(),
            k.as_str(),
            v.as_str(),
            crate::UntypedPolicy::Drop,
        );
        if outcome == crate::StyleKvOutcome::Typed {
            if (k == "background" || k == "backgroundColor" || k == "background-color")
                && v.contains("gradient")
            {
                proto_node
                    .layout_style_mut()
                    .css_passthrough_mut()
                    .insert("background", v.as_str());
            }
            if k == "border" {
                proto_node.layout_style_mut().css_passthrough_mut().insert("border", v.as_str());
            }
            continue;
        }
        // A value the typed field could not carry (`width: "fit-content"`), or
        // carried as a stand-in (`inset: "0 auto"`), is a style all the same:
        // web renders it from `css_passthrough`, which it emits after the typed
        // fields so the authored declaration wins. It is never a component
        // prop.
        let value_not_carried_as_written = matches!(outcome, crate::StyleKvOutcome::Untyped);
        if outcome == crate::StyleKvOutcome::WebOnly
            || value_not_carried_as_written
            || WEB_ONLY_CUSTOM_STYLE_KEYS.contains(&k.as_str())
        {
            proto_node.layout_style_mut().css_passthrough_mut().insert(k.as_str(), v.as_str());
            continue;
        }
        if !RESERVED_WORDS.contains(&k.as_str()) {
            let mut lit = layout_rust_proto::LiteralValue::new();
            if v == "true" {
                lit.set_bool_value(true);
            } else if v == "false" {
                lit.set_bool_value(false);
            } else if let Ok(n) = v.parse::<i64>() {
                lit.set_int_value(n);
            } else if let Ok(f) = v.parse::<f64>() {
                lit.set_double_value(f);
            } else {
                lit.set_string_value(v.clone());
            }
            proto_node.component_props_mut().insert(k.as_str(), lit);
        }
    }
}

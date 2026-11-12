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

//! The v1 mobile cascade (`CoreStyleSheetResolver::apply_classes_to_node`), frozen when the core
//! switched to the precompiled `StyleTable`. It is the reference `LinkOptions::LEGACY` is checked
//! against; nothing ships it.

use std::collections::HashMap;

use layout_rust_proto::{Layer, LayoutStyle, LayoutStyleView, StyleClass, StyleSheet, UINodeMut};
use protobuf::MergeFrom as _;

/// Cascades `src` over `dst` with proto merge, except that `box-shadow` and `text-shadow` replace.
pub fn merge_layout_style(dst: &mut LayoutStyle, src: LayoutStyleView<'_>) {
    if !src.box_shadows().is_empty() {
        dst.box_shadows_mut().clear();
    }
    if src.has_text_style() && dst.has_text_style() && !src.text_style().text_shadows().is_empty() {
        dst.text_style_mut().text_shadows_mut().clear();
    }
    dst.merge_from(src);
}

#[derive(Default)]
pub struct LegacyCascade {
    class_map: HashMap<String, StyleClass>,
}

impl LegacyCascade {
    /// Ingests `sheet`; a later definition of a class name replaces the earlier one.
    pub fn load_stylesheet(&mut self, sheet: &StyleSheet) {
        for cls in sheet.classes() {
            if !cls.class_name().is_empty() && cls.media().is_empty() {
                self.class_map.insert(cls.class_name().to_string(), cls.to_owned());
            }
        }
        for layer in sheet.layers() {
            let layer_enum = layer.layer();
            for cls in layer.classes() {
                if !cls.class_name().is_empty() && cls.media().is_empty() {
                    let mut owned = cls.to_owned();
                    if owned.layer() == Layer::Unspecified && layer_enum != Layer::Unspecified {
                        owned.set_layer(layer_enum);
                    }
                    self.class_map.insert(cls.class_name().to_string(), owned);
                }
            }
        }
    }

    /// Folds the node's classes (layer order, then class-list order) and state styles into it;
    /// the node's own inline style wins field by field.
    pub fn apply_classes_to_node(&self, mut node: UINodeMut<'_>) {
        if node.class_selectors().is_empty() || self.class_map.is_empty() {
            return;
        }
        fn layer_priority(layer: Layer) -> u8 {
            match layer {
                Layer::Components => 1,
                Layer::App => 2,
                Layer::Atomic => 3,
                _ => 2,
            }
        }
        let is_disabled = node.disabled() || node.a11y_disabled();
        let is_checked = node.checked() || node.a11y_checked();
        let is_selected = node.is_selected() || node.a11y_selected();
        let is_invalid = node.a11y_invalid();

        let mut matched: Vec<&StyleClass> = node
            .class_selectors()
            .iter()
            .filter_map(|sel| {
                let name = sel.to_str().unwrap_or_default();
                self.class_map.get(name.strip_prefix('.').unwrap_or(name))
            })
            .collect();
        matched.sort_by_key(|cls| layer_priority(cls.layer()));

        let mut base: Option<LayoutStyle> = None;
        let mut hover: Option<LayoutStyle> = None;
        let mut active: Option<LayoutStyle> = None;
        let mut class_anim = None;
        for cls in matched {
            let mut fold = |slot: &mut Option<LayoutStyle>, on: bool, has: bool, s| {
                if on && has {
                    merge_layout_style(slot.get_or_insert_with(LayoutStyle::new), s);
                }
            };
            fold(&mut base, true, cls.has_base_style(), cls.base_style());
            fold(&mut base, is_disabled, cls.has_disabled_style(), cls.disabled_style());
            fold(&mut base, is_checked, cls.has_checked_style(), cls.checked_style());
            fold(&mut base, is_selected, cls.has_selected_style(), cls.selected_style());
            fold(&mut base, is_invalid, cls.has_invalid_style(), cls.invalid_style());
            fold(&mut hover, true, cls.has_hover_style(), cls.hover_style());
            fold(&mut active, true, cls.has_active_style(), cls.active_style());
            if cls.has_animation() {
                class_anim = Some(cls.animation().to_owned());
            }
        }
        if let Some(mut merged) = base {
            if node.has_layout_style() {
                merge_layout_style(&mut merged, node.layout_style());
            }
            node.set_layout_style(merged);
        }
        if let Some(mut merged) = hover {
            if node.has_hover_style() && node.hover_style().has_layout_style() {
                merge_layout_style(&mut merged, node.hover_style().layout_style());
            }
            node.hover_style_mut().set_layout_style(merged);
        }
        if let Some(mut merged) = active {
            if node.has_active_style() && node.active_style().has_layout_style() {
                merge_layout_style(&mut merged, node.active_style().layout_style());
            }
            node.active_style_mut().set_layout_style(merged);
        }
        if let Some(anim) = class_anim {
            if !node.has_animation() {
                node.set_animation(anim);
            }
        }
    }
}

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

//! `TokenValue`: typed design-token values.

use super::*;

/// A design-token-capable value inside a `LayoutStyle`, as visited by [`for_each_token_value`].
pub enum TokenValue<'a> {
    Color(ColorValueMut<'a>),
    Dimension(DimensionValueMut<'a>),
    /// `text_style.line_height`: a dimension whose small token values are `em` multipliers
    /// rather than lengths.
    LineHeight(DimensionValueMut<'a>),
    SurfaceMaterial(SurfaceMaterialValueMut<'a>),
}

/// Calls `f` on every `ColorValue` / `DimensionValue` that `ls` sets (sizes, gap, insets, radii,
/// borders, outline, transform, text, shadows, gradient stops, accent color). Absent sub-messages
/// are not created. The one walk every token pass shares: the linker interning `token_key`s into
/// `token_id`s, and the core resolving either into literal values.
pub fn for_each_token_value(mut ls: LayoutStyleMut<'_>, f: &mut dyn FnMut(TokenValue<'_>)) {
    macro_rules! dim {
        ($has:ident, $get:ident) => {
            if ls.$has() {
                f(TokenValue::Dimension(ls.$get()));
            }
        };
    }
    dim!(has_width, width_mut);
    dim!(has_height, height_mut);
    dim!(has_min_width, min_width_mut);
    dim!(has_max_width, max_width_mut);
    dim!(has_min_height, min_height_mut);
    dim!(has_max_height, max_height_mut);
    dim!(has_gap, gap_mut);
    dim!(has_row_gap, row_gap_mut);
    dim!(has_column_gap, column_gap_mut);
    dim!(has_flex_basis, flex_basis_mut);
    macro_rules! insets {
        ($has:ident, $get:ident) => {
            if ls.$has() {
                let mut ins = ls.$get();
                if ins.has_top() {
                    f(TokenValue::Dimension(ins.top_mut()));
                }
                if ins.has_right() {
                    f(TokenValue::Dimension(ins.right_mut()));
                }
                if ins.has_bottom() {
                    f(TokenValue::Dimension(ins.bottom_mut()));
                }
                if ins.has_left() {
                    f(TokenValue::Dimension(ins.left_mut()));
                }
                if ins.has_start() {
                    f(TokenValue::Dimension(ins.start_mut()));
                }
                if ins.has_end() {
                    f(TokenValue::Dimension(ins.end_mut()));
                }
            }
        };
    }
    insets!(has_padding, padding_mut);
    insets!(has_margin, margin_mut);
    insets!(has_inset, inset_mut);
    insets!(has_hit_slop, hit_slop_mut);
    if ls.has_radius() {
        let mut r = ls.radius_mut();
        if r.has_top_left() {
            f(TokenValue::Dimension(r.top_left_mut()));
        }
        if r.has_top_right() {
            f(TokenValue::Dimension(r.top_right_mut()));
        }
        if r.has_bottom_left() {
            f(TokenValue::Dimension(r.bottom_left_mut()));
        }
        if r.has_bottom_right() {
            f(TokenValue::Dimension(r.bottom_right_mut()));
        }
        if r.has_top_start() {
            f(TokenValue::Dimension(r.top_start_mut()));
        }
        if r.has_top_end() {
            f(TokenValue::Dimension(r.top_end_mut()));
        }
        if r.has_bottom_start() {
            f(TokenValue::Dimension(r.bottom_start_mut()));
        }
        if r.has_bottom_end() {
            f(TokenValue::Dimension(r.bottom_end_mut()));
        }
    }
    if ls.has_background_color() {
        f(TokenValue::Color(ls.background_color_mut()));
    }
    if ls.has_accent_color() {
        f(TokenValue::Color(ls.accent_color_mut()));
    }
    if ls.has_image_tint() {
        f(TokenValue::Color(ls.image_tint_mut()));
    }
    if ls.has_touch_feedback() {
        let mut tf = ls.touch_feedback_mut();
        if tf.has_color() {
            f(TokenValue::Color(tf.color_mut()));
        }
        if tf.has_corner_radius() {
            f(TokenValue::Dimension(tf.corner_radius_mut()));
        }
        if tf.has_radius() {
            f(TokenValue::Dimension(tf.radius_mut()));
        }
    }
    if ls.has_surface_material() {
        f(TokenValue::SurfaceMaterial(ls.surface_material_mut()));
    }
    if ls.has_backdrop_blur() {
        f(TokenValue::Dimension(ls.backdrop_blur_mut()));
    }
    pub(super) fn side(mut s: BorderSideMut<'_>, f: &mut dyn FnMut(TokenValue<'_>)) {
        if s.has_width_dim() {
            f(TokenValue::Dimension(s.width_dim_mut()));
        }
        if s.has_color() {
            f(TokenValue::Color(s.color_mut()));
        }
    }
    if ls.has_border() {
        side(ls.border_mut(), f);
    }
    if ls.has_border_sides() {
        let mut sides = ls.border_sides_mut();
        if sides.has_top() {
            side(sides.top_mut(), f);
        }
        if sides.has_right() {
            side(sides.right_mut(), f);
        }
        if sides.has_bottom() {
            side(sides.bottom_mut(), f);
        }
        if sides.has_left() {
            side(sides.left_mut(), f);
        }
        if sides.has_start() {
            side(sides.start_mut(), f);
        }
        if sides.has_end() {
            side(sides.end_mut(), f);
        }
    }
    if ls.has_outline() {
        let mut o = ls.outline_mut();
        if o.has_width() {
            f(TokenValue::Dimension(o.width_mut()));
        }
        if o.has_offset() {
            f(TokenValue::Dimension(o.offset_mut()));
        }
        if o.has_color() {
            f(TokenValue::Color(o.color_mut()));
        }
    }
    if ls.has_transform() {
        let mut t = ls.transform_mut();
        if t.has_translate_x() {
            f(TokenValue::Dimension(t.translate_x_mut()));
        }
        if t.has_translate_y() {
            f(TokenValue::Dimension(t.translate_y_mut()));
        }
    }
    if ls.has_text_style() {
        let mut ts = ls.text_style_mut();
        if ts.has_font_size() {
            f(TokenValue::Dimension(ts.font_size_mut()));
        }
        if ts.has_letter_spacing() {
            f(TokenValue::Dimension(ts.letter_spacing_mut()));
        }
        if ts.has_line_height() {
            f(TokenValue::LineHeight(ts.line_height_mut()));
        }
        if ts.has_color() {
            f(TokenValue::Color(ts.color_mut()));
        }
        if ts.has_fade_width() {
            f(TokenValue::Dimension(ts.fade_width_mut()));
        }
        if ts.has_fade_offset() {
            f(TokenValue::Dimension(ts.fade_offset_mut()));
        }
        if !ts.text_shadows().is_empty() {
            let mut shadows = ts.text_shadows_mut();
            for i in 0..shadows.len() {
                if let Some(mut s) = shadows.get_mut(i) {
                    if s.has_offset_x() {
                        f(TokenValue::Dimension(s.offset_x_mut()));
                    }
                    if s.has_offset_y() {
                        f(TokenValue::Dimension(s.offset_y_mut()));
                    }
                    if s.has_blur_radius() {
                        f(TokenValue::Dimension(s.blur_radius_mut()));
                    }
                    if s.has_spread_radius() {
                        f(TokenValue::Dimension(s.spread_radius_mut()));
                    }
                    if s.has_color() {
                        f(TokenValue::Color(s.color_mut()));
                    }
                }
            }
        }
    }
    if !ls.box_shadows().is_empty() {
        let mut shadows = ls.box_shadows_mut();
        for i in 0..shadows.len() {
            if let Some(mut s) = shadows.get_mut(i) {
                if s.has_offset_x() {
                    f(TokenValue::Dimension(s.offset_x_mut()));
                }
                if s.has_offset_y() {
                    f(TokenValue::Dimension(s.offset_y_mut()));
                }
                if s.has_blur_radius() {
                    f(TokenValue::Dimension(s.blur_radius_mut()));
                }
                if s.has_spread_radius() {
                    f(TokenValue::Dimension(s.spread_radius_mut()));
                }
                if s.has_color() {
                    f(TokenValue::Color(s.color_mut()));
                }
            }
        }
    }
    if ls.has_background_gradient() {
        let mut g = ls.background_gradient_mut();
        let mut stops = g.stops_mut();
        for i in 0..stops.len() {
            if let Some(mut stop) = stops.get_mut(i) {
                if stop.has_color() {
                    f(TokenValue::Color(stop.color_mut()));
                }
            }
        }
    }
}

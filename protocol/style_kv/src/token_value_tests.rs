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

use super::*;
use layout_rust_proto::LayoutStyle;

#[test]
fn visits_every_set_value_without_creating_absent_ones() {
    let mut ls = LayoutStyle::new();
    ls.width_mut().set_token_key("space-4");
    ls.padding_mut().top_mut().set_dp(4.0);
    ls.text_style_mut().line_height_mut().set_token_key("leading-tight");
    ls.text_style_mut().color_mut().set_token_key("color-text");
    let mut shadow = BoxShadowInfo::new();
    shadow.color_mut().set_argb(0xFF00_0000);
    ls.box_shadows_mut().push(shadow);

    let (mut dims, mut line_heights, mut colors) = (0, 0, 0);
    for_each_token_value(ls.as_mut(), &mut |v| match v {
        TokenValue::Dimension(_) => dims += 1,
        TokenValue::LineHeight(_) => line_heights += 1,
        TokenValue::Color(mut c) => {
            colors += 1;
            c.set_token_id(7);
        }
        TokenValue::SurfaceMaterial(_) => {}
    });
    assert_eq!((dims, line_heights, colors), (2, 1, 2));
    assert!(!ls.has_background_color() && !ls.has_margin() && !ls.has_border());
    assert_eq!(ls.text_style().color().token_id(), 7);
    assert_eq!(ls.box_shadows().get(0).unwrap().color().token_id(), 7);
}

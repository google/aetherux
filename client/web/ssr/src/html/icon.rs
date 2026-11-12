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

use aether_common::icons;

/// How the web draws an icon (one table lookup).
pub(in crate::html) struct WebIcon<'a> {
    /// The Material name (`data-icon`); empty for an `sf:` name.
    pub(in crate::html) material: &'a str,
    /// The text drawn until the web ships an icon font: the table's glyph, else the Material name.
    pub(in crate::html) glyph: &'a str,
    pub(in crate::html) mirror_rtl: bool,
    /// An outline alias (`favorite_border`): outline unless the node sets `icon_fill`.
    pub(in crate::html) implies_outline: bool,
}

/// [`WebIcon`] for icon `key`, a bare name (see [`icons::semantic_key`]).
pub(in crate::html) fn web_icon(key: &str) -> WebIcon<'_> {
    let plain =
        |name| WebIcon { material: name, glyph: name, mirror_rtl: false, implies_outline: false };
    if let Some(raw) = key.strip_prefix(icons::MATERIAL_PREFIX) {
        return plain(raw);
    }
    if key.starts_with(icons::SF_PREFIX) {
        return plain("");
    }
    match icons::table().find(key) {
        Some(m) => WebIcon {
            material: &m.entry.material,
            glyph: if m.entry.glyph.is_empty() { &m.entry.material } else { &m.entry.glyph },
            mirror_rtl: m.entry.mirror_rtl,
            implies_outline: m.implies_outline,
        },
        None => plain(key),
    }
}

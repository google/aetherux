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

//! Facet split and interning: [`ResolvedStyle`] -> `StyleTable`.
//!
//! `LayoutFacet`, `TextFacet` and `PaintFacet` reuse `LayoutStyle`'s field numbers, so a style is
//! split by partitioning its wire records by field number (and, inside `text_style`, by sub-field
//! number). The split needs no per-field code, and [`join`] (concatenation) is its exact inverse.
//! Interning keys on the facet bytes, which are canonical: records keep `LayoutStyle`'s
//! serialization order, and map entries (`css_passthrough`) are sorted.
//!
//! Design token references are interned too: a facet stores `token_id` (an index into the
//! table's `tokens` dictionary) instead of the `token_key` string, and the core resolves each id
//! once per color scheme ([`TableBuilder::style_ref`], [`materialize`] for the inverse).

use std::collections::HashMap;

use aether_style_kv::{for_each_token_value, TokenValue};
use layout_rust_proto::{LayoutStyle, StyleRef, StyleSet, StyleTable};
use protobuf::{proto, Parse as _};

use crate::cascade::{InteractionState, ResolvedStyle};

/// `LayoutStyle.text_style`.
const TEXT_STYLE: u32 = 26;
/// `TextStyle` sub-fields that are paint (`color`, `text_decoration`, `decoration_style`,
/// `user_selectable`, `text_shadows`).
const TEXT_PAINT_SUBFIELDS: [u32; 5] = [5, 7, 23, 24, 27];
/// `LayoutStyle.css_passthrough` (a map: one record per entry).
const CSS_PASSTHROUGH: u32 = 27;
/// `LayoutStyle.border` (a `BorderSide`).
const BORDER: u32 = 20;
/// `LayoutStyle.border_sides` (a `BorderInfo` of `BorderSide`s).
const BORDER_SIDES: u32 = 35;
/// `BorderSide.color`: paint. Width and style change the box, so they stay layout.
const BORDER_SIDE_COLOR: u32 = 3;

/// `LayoutStyle` fields that live in `TextFacet` (besides `text_style`'s non-paint part).
const TEXT_FIELDS: [u32; 1] = [48];
/// `LayoutStyle` fields that live in `PaintFacet` (besides `text_style`'s paint part).
const PAINT_FIELDS: [u32; 18] =
    [19, 21, 22, 23, 24, 25, 27, 33, 34, 36, 38, 39, 40, 62, 63, 64, 65, 67];
/// `LayoutStyle` fields that live in `LayoutFacet`.
const LAYOUT_FIELDS: [u32; 39] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 20, 28, 29, 30, 31, 32, 35, 37,
    41, 42, 43, 44, 45, 46, 47, 49, 58, 59, 60, 61, 66,
];

/// Splits the records of `payload` (a serialized message) by `is_paint(field)`: `(rest, paint)`.
/// A malformed payload stays whole in `rest`.
fn split_sub_records(payload: &[u8], is_paint: impl Fn(u32) -> bool) -> (Vec<u8>, Vec<u8>) {
    let mut rest = Vec::new();
    let mut paint = Vec::new();
    match records(payload) {
        Some(sub) => {
            for s in sub {
                if is_paint(s.field) {
                    paint.extend_from_slice(s.bytes);
                } else {
                    rest.extend_from_slice(s.bytes);
                }
            }
        }
        None => rest.extend_from_slice(payload),
    }
    (rest, paint)
}

/// Splits one `BorderSide` payload into its layout part (width, style) and its paint part
/// (`BorderPaint`: the color).
fn split_border_side(payload: &[u8]) -> (Vec<u8>, Vec<u8>) {
    split_sub_records(payload, |f| f == BORDER_SIDE_COLOR)
}

/// The facet a `LayoutStyle` field belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Facet {
    Layout,
    Text,
    Paint,
}

/// Which facet `field` (a `LayoutStyle` field number) belongs to, or `None` for a number this
/// split does not know. `text_style` (26) is split across text and paint and reports `Text`;
/// `border` (20) and `border_sides` (35) are split across layout and paint (their colors) and
/// report `Layout`.
pub fn facet_of(field: u32) -> Option<Facet> {
    if field == TEXT_STYLE || TEXT_FIELDS.contains(&field) {
        Some(Facet::Text)
    } else if PAINT_FIELDS.contains(&field) {
        Some(Facet::Paint)
    } else if LAYOUT_FIELDS.contains(&field) {
        Some(Facet::Layout)
    } else {
        None
    }
}

/// One wire record: its field number and its full encoding (tag included).
struct Record<'a> {
    field: u32,
    bytes: &'a [u8],
    /// The payload of a length-delimited record.
    payload: Option<&'a [u8]>,
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut out = 0u64;
    for shift in (0..64).step_by(7) {
        let b = *buf.get(*pos)?;
        *pos += 1;
        out |= u64::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return Some(out);
        }
    }
    None
}

fn write_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// Splits `buf` into records. `None` on malformed input or a group (proto3 has none).
fn records(buf: &[u8]) -> Option<Vec<Record<'_>>> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < buf.len() {
        let start = pos;
        let tag = read_varint(buf, &mut pos)?;
        let field = u32::try_from(tag >> 3).ok()?;
        let mut payload = None;
        match tag & 7 {
            0 => {
                read_varint(buf, &mut pos)?;
            }
            1 => pos += 8,
            2 => {
                let len = usize::try_from(read_varint(buf, &mut pos)?).ok()?;
                let end = pos.checked_add(len)?;
                payload = Some(buf.get(pos..end)?);
                pos = end;
            }
            5 => pos += 4,
            _ => return None,
        }
        if pos > buf.len() {
            return None;
        }
        out.push(Record { field, bytes: &buf[start..pos], payload });
    }
    Some(out)
}

/// Appends a length-delimited record for `field` holding `payload`.
fn push_len_delimited(out: &mut Vec<u8>, field: u32, payload: &[u8]) {
    write_varint(out, (u64::from(field) << 3) | 2);
    write_varint(out, payload.len() as u64);
    out.extend_from_slice(payload);
}

/// The serialized facets of one style.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FacetBytes {
    pub layout: Vec<u8>,
    pub text: Vec<u8>,
    pub paint: Vec<u8>,
}

/// Splits a serialized `LayoutStyle` into its facets. Unknown field numbers go to the layout facet
/// (they would be unknown fields there too, and the `facet_partition_covers_layout_style` test
/// keeps the tables complete).
pub fn split_bytes(style: &[u8]) -> FacetBytes {
    let mut out = FacetBytes::default();
    let Some(recs) = records(style) else {
        out.layout = style.to_vec();
        return out;
    };
    let mut passthrough: Vec<&[u8]> = Vec::new();
    for r in recs {
        if r.field == TEXT_STYLE {
            // Proto merge semantics: several `text_style` records merge, so their sub-records
            // can be re-grouped freely.
            let payload = r.payload.unwrap_or_default();
            let (text_sub, paint_sub) =
                split_sub_records(payload, |f| TEXT_PAINT_SUBFIELDS.contains(&f));
            if !text_sub.is_empty() {
                push_len_delimited(&mut out.text, TEXT_STYLE, &text_sub);
            }
            if !paint_sub.is_empty() {
                push_len_delimited(&mut out.paint, TEXT_STYLE, &paint_sub);
            }
            continue;
        }
        if r.field == BORDER {
            // A border color is paint (`PaintFacet.border`), so a hover that only recolors the
            // border is paint-only; merging the two facets rebuilds the `BorderSide`.
            let (layout_sub, paint_sub) = split_border_side(r.payload.unwrap_or_default());
            if !layout_sub.is_empty() {
                push_len_delimited(&mut out.layout, BORDER, &layout_sub);
            }
            if !paint_sub.is_empty() {
                push_len_delimited(&mut out.paint, BORDER, &paint_sub);
            }
            continue;
        }
        if r.field == BORDER_SIDES {
            // Each side splits like `border`; `PaintFacet.border_sides` keeps the side numbers.
            let payload = r.payload.unwrap_or_default();
            let mut layout_sides = Vec::new();
            let mut paint_sides = Vec::new();
            match records(payload) {
                Some(sides) => {
                    for side in sides {
                        let Some(side_payload) = side.payload else {
                            layout_sides.extend_from_slice(side.bytes);
                            continue;
                        };
                        let (layout_sub, paint_sub) = split_border_side(side_payload);
                        if !layout_sub.is_empty() {
                            push_len_delimited(&mut layout_sides, side.field, &layout_sub);
                        }
                        if !paint_sub.is_empty() {
                            push_len_delimited(&mut paint_sides, side.field, &paint_sub);
                        }
                    }
                }
                None => layout_sides.extend_from_slice(payload),
            }
            if !layout_sides.is_empty() {
                push_len_delimited(&mut out.layout, BORDER_SIDES, &layout_sides);
            }
            if !paint_sides.is_empty() {
                push_len_delimited(&mut out.paint, BORDER_SIDES, &paint_sides);
            }
            continue;
        }
        if r.field == CSS_PASSTHROUGH {
            passthrough.push(r.bytes);
            continue;
        }
        match facet_of(r.field).unwrap_or(Facet::Layout) {
            Facet::Layout => out.layout.extend_from_slice(r.bytes),
            Facet::Text => out.text.extend_from_slice(r.bytes),
            Facet::Paint => out.paint.extend_from_slice(r.bytes),
        }
    }
    // Map entry order is not canonical; sort so equal maps intern to one facet.
    passthrough.sort_unstable();
    passthrough.dedup();
    for p in passthrough {
        out.paint.extend_from_slice(p);
    }
    out
}

/// Splits `style` into its facets.
pub fn split(style: &LayoutStyle) -> FacetBytes {
    split_bytes(&serialize(style))
}

/// Rebuilds the serialized `LayoutStyle` from facet bytes (proto merge).
pub fn join(layout: &[u8], text: &[u8], paint: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(layout.len() + text.len() + paint.len());
    out.extend_from_slice(layout);
    out.extend_from_slice(text);
    out.extend_from_slice(paint);
    out
}

fn serialize<T: protobuf::Serialize>(msg: &T) -> Vec<u8> {
    msg.serialize().map(|b| b.to_vec()).unwrap_or_default()
}

/// The `StyleSet.interaction_states` bit of `state`.
pub fn state_bit(state: InteractionState) -> u32 {
    match state {
        InteractionState::Focus => 1,
        InteractionState::FocusVisible => 2,
        InteractionState::Hover => 4,
        InteractionState::Pressed => 8,
    }
}

/// FNV-1a, 64-bit: stable across toolchains, unlike `DefaultHasher`.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

#[derive(Default)]
struct Interner {
    items: Vec<Vec<u8>>,
    ids: HashMap<Vec<u8>, u32>,
}

impl Interner {
    /// 1-based id of `bytes`; 0 for empty.
    fn intern(&mut self, bytes: Vec<u8>) -> u32 {
        if bytes.is_empty() {
            return 0;
        }
        if let Some(id) = self.ids.get(&bytes) {
            return *id;
        }
        self.items.push(bytes.clone());
        let id = self.items.len() as u32;
        self.ids.insert(bytes, id);
        id
    }

    /// Appends an existing table's entry, keeping its id even if it repeats an earlier one.
    fn preload(&mut self, bytes: Vec<u8>) {
        self.items.push(bytes.clone());
        let id = self.items.len() as u32;
        self.ids.entry(bytes).or_insert(id);
    }
}

/// Design token names, interned to the 1-based ids facets store in `token_id`.
#[derive(Default)]
struct TokenDict {
    names: Vec<String>,
    ids: HashMap<String, u32>,
}

impl TokenDict {
    fn intern(&mut self, name: &str) -> u32 {
        if let Some(id) = self.ids.get(name) {
            return *id;
        }
        self.names.push(name.to_string());
        let id = self.names.len() as u32;
        self.ids.insert(name.to_string(), id);
        id
    }

    fn preload(&mut self, name: &str) {
        self.names.push(name.to_string());
        let id = self.names.len() as u32;
        self.ids.entry(name.to_string()).or_insert(id);
    }

    /// Rewrites every `token_key` in `style` to the `token_id` naming it.
    fn intern_style(&mut self, style: &mut LayoutStyle) {
        for_each_token_value(style.as_mut(), &mut |v| match v {
            TokenValue::Color(mut c) => {
                let key = c.token_key().to_str().unwrap_or_default().to_string();
                if c.has_token_key() && !key.is_empty() {
                    c.set_token_id(self.intern(&key));
                }
            }
            TokenValue::Dimension(mut d) | TokenValue::LineHeight(mut d) => {
                let key = d.token_key().to_str().unwrap_or_default().to_string();
                if d.has_token_key() && !key.is_empty() {
                    d.set_token_id(self.intern(&key));
                }
            }
            TokenValue::SurfaceMaterial(mut m) => {
                let key = m.token_key().to_str().unwrap_or_default().to_string();
                if m.has_token_key() && !key.is_empty() {
                    m.set_token_id(self.intern(&key));
                }
            }
        });
    }
}

/// Rewrites every `token_id` in `style` back to the `token_key` it names in `tokens` (the inverse
/// of the linker's interning). An id outside `tokens` is left as is.
pub fn expand_token_ids(style: &mut LayoutStyle, tokens: &[String]) {
    let name = |id: u32| (id >= 1).then(|| tokens.get(id as usize - 1)).flatten().cloned();
    for_each_token_value(style.as_mut(), &mut |v| match v {
        TokenValue::Color(mut c) => {
            if let Some(n) = c.has_token_id().then(|| name(c.token_id())).flatten() {
                c.set_token_key(n);
            }
        }
        TokenValue::Dimension(mut d) | TokenValue::LineHeight(mut d) => {
            if let Some(n) = d.has_token_id().then(|| name(d.token_id())).flatten() {
                d.set_token_key(n);
            }
        }
        TokenValue::SurfaceMaterial(mut m) => {
            if let Some(n) = m.has_token_id().then(|| name(m.token_id())).flatten() {
                m.set_token_key(n);
            }
        }
    });
}

/// The entry count of each kind of a table, which is also the largest id of each kind it holds.
/// A route table records its app table's as its bases.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bases {
    pub layout: u32,
    pub text: u32,
    pub paint: u32,
    pub set: u32,
    /// `tokens` entries.
    pub token: u32,
}

impl Bases {
    /// The entry counts of `table`.
    pub fn count(table: &StyleTable) -> Self {
        Self {
            layout: table.layouts().len() as u32,
            text: table.texts().len() as u32,
            paint: table.paints().len() as u32,
            set: table.sets().len() as u32,
            token: table.tokens().len() as u32,
        }
    }

    /// The bases `table` records (all zero for an app table).
    pub fn of(table: &StyleTable) -> Self {
        Self {
            layout: table.layout_base(),
            text: table.text_base(),
            paint: table.paint_base(),
            set: table.set_base(),
            token: table.token_base(),
        }
    }

    /// Records these as `table`'s bases.
    pub fn write(self, table: &mut StyleTable) {
        table.set_layout_base(self.layout);
        table.set_text_base(self.text);
        table.set_paint_base(self.paint);
        table.set_set_base(self.set);
        table.set_token_base(self.token);
    }
}

/// Sets `table.styles_hash` to the FNV-1a hash of its content (every other field).
pub fn stamp_hash(table: &mut StyleTable) {
    table.set_styles_hash("");
    let hash = fnv1a64(&serialize(table));
    table.set_styles_hash(format!("{hash:016x}"));
}

/// Builds one `StyleTable`, interning facets and sets: an app table, or with
/// [`TableBuilder::extending`] a route table over one.
#[derive(Default)]
pub struct TableBuilder {
    layouts: Interner,
    texts: Interner,
    paints: Interner,
    sets: Interner,
    tokens: TokenDict,
    /// The app table this builder extends: its hash and entry counts. Empty for an app table.
    app_hash: String,
    base: Bases,
}

impl TableBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// A builder for a route table over `app`: a style `app` already holds interns to its id, and
    /// [`Self::finish`] emits only the rest, with ids above `app`'s.
    pub fn extending(app: &StyleTable) -> Self {
        let mut b = Self::default();
        for f in app.layouts() {
            b.layouts.preload(serialize(&f.to_owned()));
        }
        for f in app.texts() {
            b.texts.preload(serialize(&f.to_owned()));
        }
        for f in app.paints() {
            b.paints.preload(serialize(&f.to_owned()));
        }
        for s in app.sets() {
            b.sets.preload(serialize(&s.to_owned()));
        }
        for t in app.tokens() {
            b.tokens.preload(t.to_str().unwrap_or_default());
        }
        b.app_hash = app.styles_hash().to_string();
        b.base = Bases::count(app);
        b
    }

    /// Interns the facets of `style`, with its token references interned into the table's
    /// `tokens` dictionary. `css_passthrough` is web-only (web SSR resolves from the rules, and
    /// native renderers never read it), so it is left out of the mobile table.
    pub fn style_ref(&mut self, style: &LayoutStyle) -> StyleRef {
        let mut native = style.clone();
        native.css_passthrough_mut().clear();
        self.tokens.intern_style(&mut native);
        let f = split(&native);
        proto!(StyleRef {
            layout: self.layouts.intern(f.layout),
            text: self.texts.intern(f.text),
            paint: self.paints.intern(f.paint),
        })
    }

    /// Interns `resolved` and returns its StyleSet id, or 0 when it is empty (no declarations, no
    /// states, no animation).
    pub fn intern(&mut self, resolved: &ResolvedStyle) -> u32 {
        let mut set = StyleSet::new();
        for combo in &resolved.combos {
            let r = self.style_ref(combo);
            set.combos_mut().push(r);
        }
        let states = resolved.states.iter().fold(0, |m, s| m | state_bit(*s));
        set.set_interaction_states(states);
        if let Some(anim) = &resolved.animation {
            set.set_animation(anim.clone());
        }
        let only_empty_base = set.combos().len() == 1
            && set
                .combos()
                .get(0)
                .is_some_and(|c| c.layout() == 0 && c.text() == 0 && c.paint() == 0);
        if only_empty_base && states == 0 && resolved.animation.is_none() {
            return 0;
        }
        self.sets.intern(serialize(&set))
    }

    /// How many set ids this builder hands out, the app table's included.
    pub fn set_count(&self) -> usize {
        self.sets.items.len()
    }

    /// Whether anything was interned that the app table being extended lacks (always, for a
    /// non-empty app table builder).
    pub fn has_new_entries(&self) -> bool {
        self.layouts.items.len() as u32 > self.base.layout
            || self.texts.items.len() as u32 > self.base.text
            || self.paints.items.len() as u32 > self.base.paint
            || self.sets.items.len() as u32 > self.base.set
            || self.tokens.names.len() as u32 > self.base.token
    }

    /// The finished table, with `styles_hash` over its content. For a builder
    /// [extending](Self::extending) an app table, a route table: only the entries the app table
    /// lacks, with its bases and `app_table_hash`.
    pub fn finish(self) -> StyleTable {
        let mut table = StyleTable::new();
        for b in &self.layouts.items[self.base.layout as usize..] {
            table.layouts_mut().push(layout_rust_proto::LayoutFacet::parse(b).unwrap_or_default());
        }
        for b in &self.texts.items[self.base.text as usize..] {
            table.texts_mut().push(layout_rust_proto::TextFacet::parse(b).unwrap_or_default());
        }
        for b in &self.paints.items[self.base.paint as usize..] {
            table.paints_mut().push(layout_rust_proto::PaintFacet::parse(b).unwrap_or_default());
        }
        for b in &self.sets.items[self.base.set as usize..] {
            table.sets_mut().push(StyleSet::parse(b).unwrap_or_default());
        }
        for t in &self.tokens.names[self.base.token as usize..] {
            table.tokens_mut().push(t.as_str());
        }
        table.set_app_table_hash(self.app_hash.as_str());
        self.base.write(&mut table);
        stamp_hash(&mut table);
        table
    }
}

/// `route` appended to `app`: one table in which `route`'s ids index directly, as they do once a
/// client has loaded both. `None` when `route` does not extend a table of `app`'s size (its bases
/// are not `app`'s entry counts). Ids index the result the same way they index the pair, so
/// [`materialize`] reads route styles through it.
pub fn overlay(app: &StyleTable, route: &StyleTable) -> Option<StyleTable> {
    if Bases::of(route) != Bases::count(app) {
        return None;
    }
    let mut out = app.clone();
    for f in route.layouts() {
        out.layouts_mut().push(f.to_owned());
    }
    for f in route.texts() {
        out.texts_mut().push(f.to_owned());
    }
    for f in route.paints() {
        out.paints_mut().push(f.to_owned());
    }
    for s in route.sets() {
        out.sets_mut().push(s.to_owned());
    }
    for t in route.tokens() {
        out.tokens_mut().push(t.to_str().unwrap_or_default());
    }
    out.set_styles_hash(route.styles_hash().to_string());
    Some(out)
}

/// The resolved `LayoutStyle` of `set_id`'s combo `combo` in `table` (the inverse of
/// [`TableBuilder::intern`], token ids expanded back to their `token_key`s), or `None` for an id
/// outside the table. Id 0 is the empty style. A route table's styles are read through
/// [`overlay`].
pub fn materialize(table: &StyleTable, set_id: u32, combo: usize) -> Option<LayoutStyle> {
    if set_id == 0 {
        return Some(LayoutStyle::new());
    }
    let set = table.sets().get(set_id as usize - 1)?;
    let r = set.combos().get(combo)?;
    let facet = |id: u32, get: &dyn Fn(usize) -> Option<Vec<u8>>| -> Option<Vec<u8>> {
        if id == 0 {
            Some(Vec::new())
        } else {
            get(id as usize - 1)
        }
    };
    let layout = facet(r.layout(), &|i| table.layouts().get(i).map(|f| serialize(&f.to_owned())))?;
    let text = facet(r.text(), &|i| table.texts().get(i).map(|f| serialize(&f.to_owned())))?;
    let paint = facet(r.paint(), &|i| table.paints().get(i).map(|f| serialize(&f.to_owned())))?;
    let mut style = LayoutStyle::parse(&join(&layout, &text, &paint)).ok()?;
    let tokens: Vec<String> =
        table.tokens().iter().map(|t| t.to_str().unwrap_or_default().to_string()).collect();
    expand_token_ids(&mut style, &tokens);
    Some(style)
}

#[cfg(test)]
mod tests {
    use super::*;
    use layout_rust_proto::{BoxSizing, ListStyleType, TextDecoration, VerticalAlign};

    fn sample() -> LayoutStyle {
        let mut s = LayoutStyle::new();
        s.width_mut().set_dp(10.0);
        s.padding_mut().top_mut().set_dp(4.0);
        s.set_direction(layout_rust_proto::StackDirection::Horizontal);
        s.background_color_mut().set_argb(0xff00_00ff);
        s.set_opacity(0.5);
        s.text_style_mut().font_size_mut().set_dp(14.0);
        s.text_style_mut().set_font_weight(700);
        s.text_style_mut().color_mut().set_token_key("primary".to_string());
        s.text_style_mut().set_text_decoration(TextDecoration::Underline);
        s.set_vertical_align(VerticalAlign::Middle);
        s.set_list_style_type(ListStyleType::Decimal);
        s.set_box_sizing(BoxSizing::ContentBox);
        s.css_passthrough_mut().insert("filter", "blur(2px)");
        s.css_passthrough_mut().insert("clip-path", "circle()");
        s
    }

    #[test]
    fn facet_partition_covers_layout_style() {
        // Every number 1..=49 is in exactly one table (26 counts as text).
        for n in 1..=49u32 {
            let hits = [
                LAYOUT_FIELDS.contains(&n),
                TEXT_FIELDS.contains(&n) || n == TEXT_STYLE,
                PAINT_FIELDS.contains(&n),
            ]
            .iter()
            .filter(|b| **b)
            .count();
            assert_eq!(hits, 1, "LayoutStyle field {n}");
        }
    }

    #[test]
    fn split_then_join_round_trips() {
        let s = sample();
        let f = split(&s);
        let back = LayoutStyle::parse(&join(&f.layout, &f.text, &f.paint)).unwrap();
        assert_eq!(serialize(&back.text_style().to_owned()), serialize(&s.text_style().to_owned()));
        assert_eq!(back.width().dp(), 10.0);
        assert_eq!(back.opacity(), 0.5);
        assert_eq!(back.vertical_align(), VerticalAlign::Middle);
        assert_eq!(back.list_style_type(), ListStyleType::Decimal);
        assert_eq!(back.box_sizing(), BoxSizing::ContentBox);
        assert_eq!(back.css_passthrough().len(), 2);
    }

    #[test]
    fn facets_hold_only_their_fields() {
        let f = split(&sample());
        let layout = layout_rust_proto::LayoutFacet::parse(&f.layout).unwrap();
        assert_eq!(layout.width().dp(), 10.0);
        assert_eq!(layout.box_sizing(), BoxSizing::ContentBox);
        let text = layout_rust_proto::TextFacet::parse(&f.text).unwrap();
        assert_eq!(text.text_style().font_weight(), 700);
        assert!(!text.text_style().has_color());
        assert_eq!(text.list_style_type(), ListStyleType::Decimal);
        let paint = layout_rust_proto::PaintFacet::parse(&f.paint).unwrap();
        assert_eq!(paint.text_style().color().token_key(), "primary");
        assert_eq!(paint.text_style().text_decoration(), TextDecoration::Underline);
        assert_eq!(paint.background_color().argb(), 0xff00_00ff);
        // Re-serializing a facet reproduces the split bytes, so ids are stable.
        assert_eq!(serialize(&layout), f.layout);
        assert_eq!(serialize(&text), f.text);
    }

    #[test]
    fn border_colors_split_into_the_paint_facet() {
        let mut s = LayoutStyle::new();
        s.border_mut().set_width(2.0);
        s.border_mut().set_style(layout_rust_proto::BorderStyle::Solid);
        s.border_mut().color_mut().set_argb(0xff11_2233);
        s.border_sides_mut().top_mut().set_width(1.0);
        s.border_sides_mut().top_mut().color_mut().set_token_key("line");
        s.border_sides_mut().start_mut().color_mut().set_argb(0xff44_5566);
        let f = split(&s);
        let layout = layout_rust_proto::LayoutFacet::parse(&f.layout).unwrap();
        assert_eq!(layout.border().width(), 2.0);
        assert!(!layout.border().has_color());
        assert_eq!(layout.border_sides().top().width(), 1.0);
        assert!(!layout.border_sides().top().has_color());
        assert!(!layout.border_sides().has_start(), "a color-only side has no layout part");
        let paint = layout_rust_proto::PaintFacet::parse(&f.paint).unwrap();
        assert_eq!(paint.border().color().argb(), 0xff11_2233);
        assert_eq!(paint.border_sides().top().color().token_key(), "line");
        assert_eq!(paint.border_sides().start().color().argb(), 0xff44_5566);
        // The facets merge back into the original borders.
        let back = LayoutStyle::parse(&join(&f.layout, &f.text, &f.paint)).unwrap();
        assert_eq!(serialize(&back.border().to_owned()), serialize(&s.border().to_owned()));
        assert_eq!(back.border_sides().top().width(), 1.0);
        assert_eq!(back.border_sides().top().color().token_key(), "line");
        assert_eq!(back.border_sides().start().color().argb(), 0xff44_5566);
        // A recolor alone changes only the paint facet.
        let mut recolored = s.clone();
        recolored.border_mut().color_mut().set_argb(0xff00_ff00);
        let g = split(&recolored);
        assert_eq!(g.layout, f.layout);
        assert_ne!(g.paint, f.paint);
    }

    /// A `StyleOverride`'s dirty phase is declared statically per field
    /// (`aether_style_kv::StyleFieldSpec::phases`); it must name exactly the facets the split
    /// puts the field's value in, or a host would skip a pass the change needs.
    #[test]
    fn every_style_field_declares_the_facets_it_splits_into() {
        let sample = |key: &str| match key {
            "aspectRatio" | "lineHeight" => "1.5",
            "flexDirection" => "row-reverse",
            "justifyContent" | "alignItems" | "alignSelf" | "justifyItems" | "justifySelf"
            | "alignContent" | "textAlign" => "center",
            "flexGrow" | "flexShrink" | "zIndex" | "maxLines" => "3",
            "position" => "absolute",
            "display" => "none",
            "overflow" => "hidden",
            "cursor" => "pointer",
            "pointerEvents" => "none",
            "fontWeight" => "700",
            "fontFamily" => "serif",
            "fontStyle" => "italic",
            "background" | "color" | "borderColor" | "imageTint" | "touchFeedbackColor" => {
                "#ff0000"
            }
            "touchFeedbackEnabled" | "touchFeedbackClipToView" | "userSelectable" => "true",
            "opacity" => "0.5",
            "boxShadow" | "textShadow" => "0 1px 2px #000000",
            "transform" => "rotate(45deg)",
            "textDecoration" => "underline",
            "outline" | "border" => "2px solid #ff0000",
            "surfaceMaterial" => "liquid-glass",
            _ => "7px",
        };
        for spec in aether_style_kv::STYLE_FIELD_SPECS {
            // Core-only fields never reach the linker; their phases are what the core reports
            // for its own write (`layoutDirection` restyles every facet).
            if aether_style_kv::CORE_ONLY_STYLE_FIELDS.contains(&spec.field) {
                continue;
            }
            let mut s = LayoutStyle::new();
            if spec.key == "borderColor" {
                s.border_mut().set_width(1.0);
            }
            assert!(
                aether_style_kv::apply_style_override(&mut s, spec.field, sample(spec.key)),
                "{}: the sample value parses",
                spec.key
            );
            let f = split(&s);
            let base = if spec.key == "borderColor" {
                let mut b = LayoutStyle::new();
                b.border_mut().set_width(1.0);
                split(&b)
            } else {
                split(&LayoutStyle::new())
            };
            let mut phases = 0;
            for (facet, bit) in [
                (&f.layout != &base.layout, aether_style_kv::STYLE_PHASE_LAYOUT),
                (&f.text != &base.text, aether_style_kv::STYLE_PHASE_TEXT),
                (&f.paint != &base.paint, aether_style_kv::STYLE_PHASE_PAINT),
            ] {
                if facet {
                    phases |= bit;
                }
            }
            assert_eq!(phases, spec.phases, "{}: declared vs split facets", spec.key);
        }
    }

    #[test]
    fn equal_styles_intern_once_and_materialize_back() {
        let mut b = TableBuilder::new();
        let resolved = |s: LayoutStyle| ResolvedStyle {
            base: s.clone(),
            states: vec![],
            combos: vec![s],
            animation: None,
            matched: vec![],
            unmatched_classes: vec![],
            notes: vec![],
        };
        let a = b.intern(&resolved(sample()));
        let a2 = b.intern(&resolved(sample()));
        let mut other = sample();
        other.set_opacity(1.0);
        let c = b.intern(&resolved(other));
        assert_eq!(a, a2);
        assert_ne!(a, c);
        assert_eq!(b.intern(&resolved(LayoutStyle::new())), 0);
        let table = b.finish();
        assert_eq!(table.sets().len(), 2);
        // Layout and text facets are shared between the two sets.
        assert_eq!(table.layouts().len(), 1);
        assert_eq!(table.texts().len(), 1);
        assert_eq!(table.paints().len(), 2);
        assert_eq!(table.styles_hash().to_str().unwrap().len(), 16);
        // Map serialization order is unspecified, so compare `css_passthrough` as a sorted list.
        let normalized = |mut s: LayoutStyle| {
            let mut map: Vec<(String, String)> =
                s.css_passthrough().iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
            map.sort();
            s.css_passthrough_mut().clear();
            (serialize(&s), map)
        };
        let back = materialize(&table, a, 0).unwrap();
        // `css_passthrough` is web-only and never reaches the mobile table.
        assert!(back.css_passthrough().is_empty());
        let mut native = sample();
        native.css_passthrough_mut().clear();
        assert_eq!(normalized(back), normalized(native));
    }

    fn tokened(width: &str, background: &str) -> LayoutStyle {
        let mut s = LayoutStyle::new();
        s.width_mut().set_token_key(width);
        s.background_color_mut().set_token_key(background);
        s
    }

    #[test]
    fn token_keys_are_interned_into_the_dictionary_and_expanded_back() {
        let resolved = |s: LayoutStyle| ResolvedStyle {
            base: s.clone(),
            states: vec![],
            combos: vec![s],
            animation: None,
            matched: vec![],
            unmatched_classes: vec![],
            notes: vec![],
        };
        let mut b = TableBuilder::new();
        let a = b.intern(&resolved(tokened("space-4", "color-surface")));
        let z = b.intern(&resolved(tokened("space-4", "color-text")));
        let app = b.finish();
        let names: Vec<&str> = app.tokens().iter().map(|t| t.to_str().unwrap()).collect();
        assert_eq!(names, ["space-4", "color-surface", "color-text"]);
        let layout = app.layouts().get(0).unwrap();
        assert_eq!((layout.width().token_id(), layout.width().has_token_key()), (1, false));
        assert_eq!(app.paints().get(1).unwrap().background_color().token_id(), 3);
        assert_eq!(
            serialize(&materialize(&app, a, 0).unwrap()),
            serialize(&tokened("space-4", "color-surface"))
        );
        assert_eq!(
            serialize(&materialize(&app, z, 0).unwrap()),
            serialize(&tokened("space-4", "color-text"))
        );

        // A route table lists only the tokens its app table lacks, numbered above `token_base`.
        let mut route = TableBuilder::extending(&app);
        let r = route.intern(&resolved(tokened("space-8", "color-text")));
        let route = route.finish();
        let names: Vec<&str> = route.tokens().iter().map(|t| t.to_str().unwrap()).collect();
        assert_eq!((route.token_base(), names), (3, vec!["space-8"]));
        assert_eq!(route.layouts().get(0).unwrap().width().token_id(), 4);
        let both = overlay(&app, &route).unwrap();
        assert_eq!(
            serialize(&materialize(&both, r, 0).unwrap()),
            serialize(&tokened("space-8", "color-text"))
        );
    }
}

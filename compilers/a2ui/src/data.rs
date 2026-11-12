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

//! The A2UI data model, flattened into Aether state keys.
//!
//! A2UI addresses data with RFC 6901 JSON Pointers (`/contact/email`). Aether
//! state is a flat map of keys whose values may be lists or structs, and its
//! inputs write one key (`UINode.input_state_key`). So that an input bound to
//! `/contact/email` writes the same key a `Text` bound to it reads, objects are
//! flattened to dotted leaf keys (`contact.email`) and only *leaves* -- scalars,
//! lists, and empty objects -- are stored. Lists stay whole: a repeater iterates
//! one list-valued key, and its rows are read through the item variable.
//!
//! Leaves are borrowed [`Value`]s from the parsed document; nothing is copied
//! until the screen's `initial_state` is written, directly into the arena.

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::json::Value;

/// Parses an RFC 6901 JSON Pointer into its unescaped segments. `""` and `"/"`
/// both address the whole document. A pointer without a leading `/` is a
/// relative path (collection scope) and is split the same way.
pub fn pointer_segments(pointer: &str) -> Vec<Cow<'_, str>> {
    let trimmed = pointer.strip_prefix('/').unwrap_or(pointer);
    if trimmed.is_empty() {
        return Vec::new();
    }
    trimmed
        .split('/')
        .map(|seg| {
            if seg.contains('~') {
                Cow::Owned(seg.replace("~1", "/").replace("~0", "~"))
            } else {
                Cow::Borrowed(seg)
            }
        })
        .collect()
}

/// Whether `segment` is a list index (`0`, `12`, never `01`).
pub fn is_index_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment.bytes().all(|b| b.is_ascii_digit())
        && (segment == "0" || !segment.starts_with('0'))
}

/// A pointer segment as a state-key segment: `.` would read as a path
/// separator, so it is replaced. Everything else is kept verbatim (the web
/// transcoder subscripts non-identifier segments, so `item-list` is safe).
pub fn key_segment(segment: &str) -> Cow<'_, str> {
    if segment.contains('.') {
        Cow::Owned(segment.replace('.', "_"))
    } else {
        Cow::Borrowed(segment)
    }
}

/// Joins `segments` into a relative state key (`contact.email`).
pub fn join_key<S: AsRef<str>>(segments: &[S]) -> String {
    let mut out = String::with_capacity(segments.iter().map(|s| s.as_ref().len() + 1).sum());
    for (i, s) in segments.iter().enumerate() {
        if i > 0 {
            out.push('.');
        }
        out.push_str(&key_segment(s.as_ref()));
    }
    out
}

/// What [`DataModel::update`] could not apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataModelIssue {
    /// `path` was the root but `value` was not an object.
    RootNotObject,
}

/// An update addressed inside a list-valued leaf (`/items/3`, `/items/0/name`).
/// Lists are stored whole and borrowed, so such updates are kept in order and
/// applied when the leaf's `LiteralValue` is written ([`apply_list_patch`]).
#[derive(Clone, Debug)]
pub struct ListPatch<'d> {
    /// The list leaf's key.
    pub list_key: String,
    /// The pointer segments below the list (unescaped, unsanitized).
    pub segments: Vec<String>,
    /// The replacement value, or `None` when a v0.9 `updateDataModel` omitted
    /// `value` to delete the key at `path`.
    pub value: Option<Value<'d>>,
}

/// The flattened data model of one surface.
#[derive(Default, Clone)]
pub struct DataModel<'d> {
    leaves: BTreeMap<String, Value<'d>>,
    patches: Vec<ListPatch<'d>>,
}

impl<'d> DataModel<'d> {
    pub fn new() -> Self {
        Self { leaves: BTreeMap::new(), patches: Vec::new() }
    }

    /// Element-level updates of list leaf `key`, in arrival order.
    pub fn patches_for<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a ListPatch<'d>> + 'a {
        self.patches.iter().filter(move |p| p.list_key == key)
    }

    /// Every element-level update.
    pub fn patches(&self) -> &[ListPatch<'d>] {
        &self.patches
    }

    /// Applies an `updateDataModel` (`value: null` deletes).
    pub fn update(&mut self, pointer: &str, value: Value<'d>) -> Result<(), DataModelIssue> {
        let segments = pointer_segments(pointer);
        if segments.is_empty() {
            if value.is_null() {
                self.leaves.clear();
                self.patches.clear();
                return Ok(());
            }
            if !value.is_object() {
                return Err(DataModelIssue::RootNotObject);
            }
            self.leaves.clear();
            self.patches.clear();
            for (k, v) in value.members() {
                self.flatten(key_segment(k).into_owned(), v);
            }
            return Ok(());
        }
        // An ancestor that is already a leaf: a list cannot be patched in
        // place; a scalar (or empty object) is replaced by the new object.
        for depth in 1..segments.len() {
            let ancestor = join_key(&segments[..depth]);
            if let Some(leaf) = self.leaves.get(&ancestor) {
                if leaf.is_array() {
                    let segments = segments[depth..].iter().map(|s| s.to_string()).collect();
                    self.patches.push(ListPatch {
                        list_key: ancestor,
                        segments,
                        value: Some(value),
                    });
                    return Ok(());
                }
                self.leaves.remove(&ancestor);
                break;
            }
        }
        let key = join_key(&segments);
        self.remove_subtree(&key);
        if !value.is_null() {
            self.flatten(key, value);
        }
        Ok(())
    }

    /// Removes the key or subtree at `pointer` (used by v0.9 `updateDataModel`
    /// messages that omit `"value"`).
    pub fn delete(&mut self, pointer: &str) {
        let segments = pointer_segments(pointer);
        if segments.is_empty() {
            self.leaves.clear();
            self.patches.clear();
            return;
        }
        for depth in 1..segments.len() {
            let ancestor = join_key(&segments[..depth]);
            if let Some(leaf) = self.leaves.get(&ancestor) {
                if leaf.is_array() {
                    let segments = segments[depth..].iter().map(|s| s.to_string()).collect();
                    self.patches.push(ListPatch { list_key: ancestor, segments, value: None });
                    return;
                }
                break;
            }
        }
        let key = join_key(&segments);
        self.remove_subtree(&key);
    }

    fn flatten(&mut self, key: String, value: Value<'d>) {
        if value.is_object() && value.len() > 0 {
            for (k, v) in value.members() {
                let mut child = String::with_capacity(key.len() + 1 + k.len());
                child.push_str(&key);
                child.push('.');
                child.push_str(&key_segment(k));
                self.flatten(child, v);
            }
        } else {
            self.leaves.insert(key, value);
        }
    }

    fn remove_subtree(&mut self, key: &str) {
        self.leaves.remove(key);
        let prefix = format!("{key}.");
        self.patches.retain(|p| p.list_key != key && !p.list_key.starts_with(&prefix));
        let doomed: Vec<String> = self
            .leaves
            .range(prefix.clone()..)
            .take_while(|(k, _)| k.starts_with(&prefix))
            .map(|(k, _)| k.clone())
            .collect();
        for k in doomed {
            self.leaves.remove(&k);
        }
    }

    /// The leaf stored at `key`, if `key` is a leaf.
    pub fn leaf(&self, key: &str) -> Option<Value<'d>> {
        self.leaves.get(key).copied()
    }

    /// Whether `key` names an object: leaves exist strictly beneath it.
    pub fn is_object_prefix(&self, key: &str) -> bool {
        if key.is_empty() {
            return !self.leaves.is_empty();
        }
        let prefix = format!("{key}.");
        self.leaves.range(prefix.clone()..).next().is_some_and(|(k, _)| k.starts_with(&prefix))
    }

    /// The leaves strictly beneath `key` (all leaves for `""`), with their
    /// keys relative to `key`.
    pub fn leaves_under<'a>(
        &'a self,
        key: &'a str,
    ) -> impl Iterator<Item = (&'a str, Value<'d>)> + 'a {
        let prefix: String = if key.is_empty() { String::new() } else { format!("{key}.") };
        let plen = prefix.len();
        self.leaves
            .range(prefix.clone()..)
            .take_while(move |(k, _)| k.starts_with(&prefix))
            .map(move |(k, v)| (&k[plen..], *v))
    }

    /// Every leaf, ordered by key.
    pub fn iter(&self) -> impl Iterator<Item = (&str, Value<'d>)> + '_ {
        self.leaves.iter().map(|(k, v)| (k.as_str(), *v))
    }

    pub fn len(&self) -> usize {
        self.leaves.len()
    }

    pub fn is_empty(&self) -> bool {
        self.leaves.is_empty()
    }
}

/// Writes `value` into `out` in place (the one JSON -> `LiteralValue`
/// encoding of `//protocol:aether_literal_json`, without an intermediate
/// `serde_json::Value`): lists and objects become native `list_value` /
/// `struct_value`, integers `int_value`, other numbers `double_value`.
pub fn write_literal(value: Value<'_>, out: &mut layout_rust_proto::LiteralValueMut<'_>) {
    if let Some(s) = value.as_str() {
        out.set_string_value(s);
    } else if let Some(b) = value.as_bool() {
        out.set_bool_value(b);
    } else if value.is_number() {
        match value.as_i64() {
            Some(i) => out.set_int_value(i),
            None => out.set_double_value(value.as_f64().unwrap_or(0.0)),
        }
    } else if value.is_array() {
        let mut list = out.list_value_mut();
        let mut items = list.items_mut();
        for el in value.elements() {
            let mut item = items.push_default();
            write_literal(el, &mut item);
        }
    } else if value.is_object() {
        let mut st = out.struct_value_mut();
        let mut fields = st.fields_mut();
        for (k, v) in value.members() {
            let mut lit = layout_rust_proto::LiteralValue::new();
            write_literal(v, &mut lit.as_mut());
            fields.insert(k, lit);
        }
    } else {
        // JSON null: Aether's value model has no typed null literal on the
        // state wire, and every client reads an absent key as null.
        out.set_string_value("");
    }
}

/// Applies one element-level update to a written list literal: replaces (or,
/// one past the end, appends) the addressed element or field; `null` deletes
/// an object field.
pub fn apply_list_patch(
    lit: &mut layout_rust_proto::LiteralValue,
    segments: &[String],
    value: Option<Value<'_>>,
) {
    let is_null = value.map_or(true, |v| v.is_null());
    let Some((head, rest)) = segments.split_first() else {
        match value {
            Some(v) => *lit = literal(v),
            None => {
                let mut empty = layout_rust_proto::LiteralValue::new();
                empty.set_string_value("");
                *lit = empty;
            }
        }
        return;
    };
    if lit.has_list_value() {
        let Ok(idx) = head.parse::<usize>() else { return };
        let mut items: Vec<layout_rust_proto::LiteralValue> =
            lit.list_value().items().iter().map(|v| v.to_owned()).collect();
        if idx < items.len() {
            apply_list_patch(&mut items[idx], rest, value);
        } else if idx == items.len() && !is_null {
            let mut fresh = layout_rust_proto::LiteralValue::new();
            apply_list_patch(&mut fresh, rest, value);
            items.push(fresh);
        } else {
            return;
        }
        let mut list = lit.list_value_mut();
        let mut out = list.items_mut();
        out.clear();
        for item in items {
            out.push(item);
        }
    } else {
        // An object (or a scalar replaced by one).
        let mut current = if lit.has_struct_value() {
            lit.struct_value().fields().get(head.as_str()).map(|v| v.to_owned())
        } else {
            None
        };
        let mut st = lit.struct_value_mut();
        let mut fields = st.fields_mut();
        if rest.is_empty() && is_null {
            fields.remove(head.as_str());
            return;
        }
        let mut child = current.take().unwrap_or_default();
        apply_list_patch(&mut child, rest, value);
        fields.insert(head.as_str(), child);
    }
}

/// An owned `LiteralValue` for `value`.
pub fn literal(value: Value<'_>) -> layout_rust_proto::LiteralValue {
    let mut lit = layout_rust_proto::LiteralValue::new();
    write_literal(value, &mut lit.as_mut());
    lit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::Doc;

    fn val<'a>(doc: &'a Doc<'a>) -> Value<'a> {
        doc.roots().next().unwrap()
    }

    #[test]
    fn pointers_unescape_and_split() {
        assert!(pointer_segments("/").is_empty());
        assert!(pointer_segments("").is_empty());
        assert_eq!(pointer_segments("/a~1b/c~0d"), vec!["a/b", "c~d"]);
        assert_eq!(pointer_segments("name"), vec!["name"]);
        assert!(is_index_segment("0") && is_index_segment("12"));
        assert!(!is_index_segment("01") && !is_index_segment("a1"));
        assert_eq!(join_key(&["a.b", "c"]), "a_b.c");
    }

    #[test]
    fn objects_flatten_to_leaf_keys_and_lists_stay_whole() {
        let doc = Doc::parse(
            r#"{"contact":{"email":"a@b.c","prefs":{"sms":true}},"items":[{"n":1}],"empty":{}}"#,
        )
        .unwrap();
        let mut dm = DataModel::new();
        dm.update("/", val(&doc)).unwrap();
        let keys: Vec<_> = dm.iter().map(|(k, _)| k.to_string()).collect();
        assert_eq!(keys, vec!["contact.email", "contact.prefs.sms", "empty", "items"]);
        assert!(dm.is_object_prefix("contact"));
        assert!(!dm.is_object_prefix("items"));
        let under: Vec<_> = dm.leaves_under("contact").map(|(k, _)| k.to_string()).collect();
        assert_eq!(under, vec!["email", "prefs.sms"]);
    }

    #[test]
    fn updates_replace_subtrees_and_null_deletes() {
        let base = Doc::parse(r#"{"contact":{"email":"x","phone":"1"},"title":"t"}"#).unwrap();
        let mut dm = DataModel::new();
        dm.update("/", val(&base)).unwrap();
        let patch = Doc::parse(r#"{"email":"y"}"#).unwrap();
        dm.update("/contact", val(&patch)).unwrap();
        assert_eq!(dm.leaf("contact.email").and_then(|v| v.as_str()), Some("y"));
        assert!(dm.leaf("contact.phone").is_none());
        let null = Doc::parse("null").unwrap();
        dm.update("/title", val(&null)).unwrap();
        assert!(dm.leaf("title").is_none());
        // A scalar replaced by an object.
        let obj = Doc::parse(r#"{"a":1}"#).unwrap();
        let scalar = Doc::parse("3").unwrap();
        dm.update("/x", val(&scalar)).unwrap();
        dm.update("/x/y", val(&obj)).unwrap();
        assert_eq!(dm.leaf("x.y.a").and_then(|v| v.as_i64()), Some(1));
    }

    #[test]
    fn list_element_updates_patch_the_written_literal() {
        let base = Doc::parse(r#"{"items":[{"n":1}]}"#).unwrap();
        let mut dm = DataModel::new();
        dm.update("/", val(&base)).unwrap();
        let two = Doc::parse("2").unwrap();
        let row = Doc::parse(r#"{"n":3}"#).unwrap();
        dm.update("/items/0/n", val(&two)).unwrap();
        dm.update("/items/1", val(&row)).unwrap();
        assert_eq!(dm.patches_for("items").count(), 2);
        let mut lit = literal(dm.leaf("items").unwrap());
        for p in dm.patches_for("items") {
            apply_list_patch(&mut lit, &p.segments, p.value);
        }
        let items = lit.list_value().items();
        assert_eq!(items.len(), 2);
        assert_eq!(items.get(0).unwrap().struct_value().fields().get("n").unwrap().int_value(), 2);
        assert_eq!(items.get(1).unwrap().struct_value().fields().get("n").unwrap().int_value(), 3);
        // Replacing the list drops its patches.
        dm.update("/items", val(&base)).unwrap();
        assert_eq!(dm.patches_for("items").count(), 0);
    }

    #[test]
    fn literal_encoding_matches_the_shared_rules() {
        let doc =
            Doc::parse(r#"{"i":3,"d":1.5,"s":"x","b":false,"l":[1,"a"],"o":{"k":true}}"#).unwrap();
        let lit = literal(val(&doc));
        let fields = lit.struct_value().fields();
        assert_eq!(fields.get("i").unwrap().int_value(), 3);
        assert_eq!(fields.get("d").unwrap().double_value(), 1.5);
        assert_eq!(fields.get("s").unwrap().string_value().to_str().unwrap(), "x");
        assert!(!fields.get("b").unwrap().bool_value());
        assert_eq!(fields.get("l").unwrap().list_value().items().len(), 2);
        assert!(fields.get("o").unwrap().struct_value().fields().get("k").unwrap().bool_value());
    }
}

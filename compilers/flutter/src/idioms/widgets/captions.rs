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

//! `Semantics(header: true, child: x)` immediately before a table in the same `children`
//! list -> the table's `TableCaption(child: x)` (a visible caption, as `<caption>` is).
//!
//! The one sibling-reading rule: it runs on a node whose children are already parsed (and
//! so already lowered: a `Table` or `TableView.list` is a `DataTable` of sections here).

use super::{reparse, Arg, Ex};
use crate::ast::{UiExpr, WidgetNode};

/// Moves every header-before-table in `node`'s `children:` into the table as its caption.
pub(super) fn attach(node: &mut WidgetNode) {
    if !node.named_args.contains_key("children") {
        return;
    }
    let mut changed = false;
    let mut i = 0;
    while i + 1 < node.children_ui.len() {
        let caption = match &node.children_ui[i] {
            UiExpr::Widget(w) => header_child(w),
            _ => None,
        };
        let Some(caption) = caption else {
            i += 1;
            continue;
        };
        let UiExpr::Widget(next) = &mut node.children_ui[i + 1] else {
            i += 1;
            continue;
        };
        if !with_caption(next, &caption) {
            i += 1;
            continue;
        }
        node.children_ui.remove(i);
        changed = true;
    }
    let _ = changed;
}

/// The child of a `Semantics(header: true, child: x)`, as written.
fn header_child(w: &WidgetNode) -> Option<crate::syntax::DartCode> {
    if w.widget_type != "Semantics"
        || !w.named_args.get("header").is_some_and(crate::syntax::DartCode::is_true)
    {
        return None;
    }
    w.named_args.get("child").cloned()
}

/// Inserts `TableCaption(child: caption)` first in the table `w` is (looking through
/// `SizedBox(child:)` / `Padding(child:)` wrappers). `false` when `w` is not a table.
fn with_caption(w: &mut WidgetNode, caption: &crate::syntax::DartCode) -> bool {
    match w.widget_type.as_str() {
        "DataTable" => {
            let Some(mut call) = Ex::from_code(w.raw_source.clone()).call() else { return false };
            let Some(kids) = call.named("children") else { return false };
            let k = kids.text();
            let k = k.strip_prefix("const").map(str::trim_start).unwrap_or(k);
            let Some(rest) = k.strip_prefix('[') else { return false };
            let kids = format!("[{}, {rest}", caption_with_padding(caption));
            for a in &mut call.args {
                if a.name.as_deref() == Some("children") {
                    *a = Arg::named("children", &kids);
                }
            }
            match reparse(&w.raw_source, &call.render(), w.span) {
                Some(table) => {
                    *w = table;
                    true
                }
                None => false,
            }
        }
        "SizedBox" | "Padding" => w.child_mut().is_some_and(|child| with_caption(child, caption)),
        _ => false,
    }
}

/// `TableCaption(child: x)`, with a `Padding(padding: p, child: x)` wrapper moved outside so it
/// folds onto the caption.
fn caption_with_padding(caption: &crate::syntax::DartCode) -> String {
    if let Some(pad) = Ex::from_code(caption.clone()).call() {
        if pad.name == "Padding" && pad.ctor.is_none() && pad.args.len() == 2 {
            if let (Some(p), Some(child)) = (pad.named("padding"), pad.named("child")) {
                return format!(
                    "Padding(padding: {}, child: TableCaption(child: {}))",
                    p.text(),
                    child.text()
                );
            }
        }
    }
    format!("TableCaption(child: {caption})")
}

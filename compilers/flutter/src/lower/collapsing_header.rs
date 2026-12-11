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

//! `CustomScrollView(slivers: [SliverAppBar.large(...), ...])` as a collapsing header
//! (STATE_SEMANTICS.md §13): the app bar's `title` and `actions` become the header, the other
//! slivers (`SliverToBoxAdapter`, `SliverList.list`, `SliverFillRemaining`) the scroll view's
//! content. `SliverAppBar.large` / `.medium` / `SliverAppBar` pick the variant; `pinned`,
//! `floating` and `snap` pick the behavior: a pinned large or medium bar collapses to its toolbar
//! row (`exitUntilCollapsed`), a pinned small bar never moves (`pinned`), and a floating bar comes
//! back on any reverse scroll (`enterAlways`). Flutter's bars do not snap unless `snap: true`.

use crate::ast::{UiExpr, WidgetNode};
use crate::lower::state_class::SetterContext;
use crate::lower::widgets::lower_ui_expr_to_tsx;
use crate::workspace::DartWorkspace;

fn flag(w: &WidgetNode, name: &str) -> bool {
    w.named_args.get(name).is_some_and(|c| c.as_str().trim() == "true")
}

/// The sliver content of a scroll view: a box adapter's or fill's child, a list's children.
fn sliver_content(ui: &UiExpr) -> Vec<&UiExpr> {
    match ui {
        UiExpr::Widget(w) => match w.widget_type.as_str() {
            "SliverToBoxAdapter" | "SliverFillRemaining" => {
                w.child_ui.as_deref().into_iter().collect()
            }
            "SliverList.list" | "SliverMainAxisGroup" => w.children_ui.iter().collect(),
            _ => vec![ui],
        },
        _ => vec![ui],
    }
}

/// The collapsing header a `CustomScrollView` whose first sliver is a `SliverAppBar` draws, as
/// TSX; `None` for any other scroll view (it lowers as before).
pub fn lower_custom_scroll_view(
    target: &WidgetNode,
    ws: &DartWorkspace,
    setter_ctx: &SetterContext,
    indent: usize,
) -> Option<String> {
    let (first, rest) = target.children_ui.split_first()?;
    let UiExpr::Widget(bar) = first else { return None };
    let variant = match bar.widget_type.as_str() {
        "SliverAppBar.large" => "large",
        "SliverAppBar.medium" => "medium",
        "SliverAppBar" => "small",
        _ => return None,
    };
    // `SliverAppBar.large` / `.medium` pin by default; `SliverAppBar` does not.
    let pinned =
        bar.named_args.get("pinned").map_or(variant != "small", |c| c.as_str().trim() == "true");
    let floating = flag(bar, "floating");
    let behavior = match (variant, pinned, floating) {
        (_, _, true) => "enterAlways",
        ("small", true, _) => "pinned",
        (_, true, _) => "exitUntilCollapsed",
        // A bar that neither pins nor floats scrolls away with the content.
        _ => "enterAlways",
    };
    let snap = flag(bar, "snap");
    let slots: Vec<&UiExpr> = bar.children_ui.iter().collect();
    let has_leading = bar.named_args.contains_key("leading")
        && slots.len() > 1
        && bar.named_args.contains_key("title");
    let leading_attr = if has_leading { " leading" } else { "" };
    let pad = "  ".repeat(indent);
    let mut out = vec![format!(
        "{pad}<CollapsingHeader variant=\"{variant}\" behavior=\"{behavior}\" snap={{{snap}}}{leading_attr} style={{{{ flexGrow: 1 }}}}>"
    )];
    out.push(format!("{pad}  <AppBar>"));
    // The parser lists a bar's slots as leading, title, actions, which matches the `leading` slot
    // order directly when `leading` is present.
    for ui in slots {
        out.push(lower_ui_expr_to_tsx(ui, ws, setter_ctx, indent + 2, true));
    }
    out.push(format!("{pad}  </AppBar>"));
    out.push(format!("{pad}  <ScrollView style={{{{ flexGrow: 1 }}}}>"));
    for sliver in rest {
        for ui in sliver_content(sliver) {
            out.push(lower_ui_expr_to_tsx(ui, ws, setter_ctx, indent + 2, true));
        }
    }
    out.push(format!("{pad}  </ScrollView>"));
    out.push(format!("{pad}</CollapsingHeader>"));
    Some(out.join("\n"))
}

#[cfg(test)]
mod tests {
    use layout_rust_proto::{CollapseBehavior, CollapsingHeaderVariant, NodeType, UIScreen};
    use protobuf::Parse;
    use std::path::Path;

    fn compile(bar: &str) -> (UIScreen, Vec<String>) {
        let src = format!(
            r#"
import 'package:flutter/material.dart';

class Inbox extends StatelessWidget {{
  const Inbox({{super.key}});
  @override
  Widget build(BuildContext context) {{
    return CustomScrollView(
      slivers: [
        {bar}
          title: const Text('Inbox'),
          actions: [IconButton(onPressed: () {{}}, icon: const Icon(Icons.search))],
        ),
        SliverList.list(
          children: const [Text('a'), Text('b'), Text('c')],
        ),
      ],
    );
  }}
}}
"#
        );
        let opts = crate::DartCompileOptions::default();
        let mut sink = crate::diag::DartDiagnosticSink::new();
        let pb = crate::compile_dart_str(&src, Path::new("inbox.dart"), &opts, &mut sink)
            .expect("compiles");
        let codes = sink.diagnostics().iter().map(|d| d.code.to_string()).collect();
        (UIScreen::parse(&pb).expect("parses"), codes)
    }

    fn find(n: layout_rust_proto::UINodeView<'_>) -> Option<layout_rust_proto::UINodeView<'_>> {
        if n.has_collapsing_header() {
            return Some(n);
        }
        n.children().iter().find_map(find)
    }

    #[test]
    fn a_pinned_large_sliver_app_bar_is_a_collapsing_header() {
        let (screen, codes) = compile("SliverAppBar.large(");
        assert!(!codes.iter().any(|c| c == "AE1108"), "{codes:?}");
        let header = find(screen.root()).expect("a collapsing header");
        let cfg = header.collapsing_header();
        assert_eq!(cfg.variant(), CollapsingHeaderVariant::Large);
        assert_eq!(cfg.behavior(), CollapseBehavior::ExitUntilCollapsed);
        assert!(cfg.has_snap() && !cfg.snap(), "Flutter's bars do not snap by default");
        let kids: Vec<_> = header.children().iter().collect();
        assert_eq!(kids.len(), 2);
        assert_eq!(kids[1].r#type(), NodeType::ScrollView);
        assert_eq!(kids[1].children().len(), 3);
    }

    #[test]
    fn floating_and_pinned_small_bars() {
        let (screen, _) = compile("SliverAppBar(floating: true, snap: true, ");
        let cfg = find(screen.root()).expect("a collapsing header").collapsing_header();
        assert_eq!(cfg.variant(), CollapsingHeaderVariant::Small);
        assert_eq!(cfg.behavior(), CollapseBehavior::EnterAlways);
        assert!(cfg.snap());
        let (screen, _) = compile("SliverAppBar(pinned: true, ");
        let cfg = find(screen.root()).expect("a collapsing header").collapsing_header();
        assert_eq!(cfg.behavior(), CollapseBehavior::Pinned);
    }
}

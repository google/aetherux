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

//! Scroll-linked state (STATE_SEMANTICS.md §13) from the Flutter listener idiom:
//!
//! ```dart
//! final _scroll = ScrollController();
//! double _offset = 0;
//! void initState() {
//!   super.initState();
//!   _scroll.addListener(() => setState(() => _offset = _scroll.offset));
//! }
//! ... ListView(controller: _scroll, ...)
//! ```
//!
//! lowers to `const _offset = useScrollOffset('scroll')` plus `id="scroll"` on the scroll view,
//! so the renderer writes `_offset` once per frame instead of running a listener. Dividing by
//! `_scroll.position.maxScrollExtent` reads progress (`useScrollProgress`) instead. The JSX
//! backend then checks that only paint-only bindings read the value (`AE1106`).

/// One `controller.addListener(() => setState(() => field = controller.offset))` listener.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScrollListener {
    /// The `ScrollController` field (`_scroll`).
    pub controller: String,
    /// The state field the listener assigns (`_offset`).
    pub field: String,
    /// Whether it assigns progress (`offset / position.maxScrollExtent`) rather than the offset.
    pub progress: bool,
}

impl ScrollListener {
    /// The scroll view id the lowered hook names: the controller without its leading `_`.
    pub fn view_id(&self) -> &str {
        self.controller.trim_start_matches('_')
    }

    /// The TSX hook declaration that replaces the field's `useState`.
    pub fn hook_line(&self) -> String {
        let hook = if self.progress { "useScrollProgress" } else { "useScrollOffset" };
        format!("  const {} = {hook}('{}');", self.field, self.view_id())
    }
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

/// The identifier that ends right before byte `end` of `s`.
fn ident_before(s: &str, end: usize) -> &str {
    let start = s[..end].rfind(|c: char| !is_ident_char(c)).map_or(0, |i| i + 1);
    &s[start..end]
}

/// The byte index just past the `)` that closes the `(` at `open`.
fn close_paren(s: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in s[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(open + i + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// The `addListener` calls in `init_body` (an `initState` body) and their source ranges.
fn listener_calls(init_body: &str) -> Vec<(ScrollListener, std::ops::Range<usize>)> {
    const CALL: &str = ".addListener(";
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(rel) = init_body[from..].find(CALL) {
        let dot = from + rel;
        let open = dot + CALL.len() - 1;
        from = open + 1;
        let controller = ident_before(init_body, dot);
        let Some(close) = close_paren(init_body, open) else { break };
        if controller.is_empty() {
            continue;
        }
        let compact: String =
            init_body[open..close].chars().filter(|c| !c.is_whitespace()).collect();
        let read = format!("={controller}.offset");
        let Some(at) = compact.find(&read) else { continue };
        let field = ident_before(&compact, at);
        if field.is_empty() || compact[..at].ends_with(['+', '-', '*', '/']) {
            continue;
        }
        let rest = &compact[at + read.len()..];
        let progress = rest.starts_with(&format!("/{controller}.position.maxScrollExtent"));
        if !progress && rest.starts_with(['/', '*', '+', '-', '.']) {
            continue;
        }
        let mut end = close;
        if init_body[end..].trim_start().starts_with(';') {
            end = init_body[end..].find(';').map_or(end, |i| end + i + 1);
        }
        let start = dot - controller.len();
        out.push((
            ScrollListener {
                controller: controller.to_string(),
                field: field.to_string(),
                progress,
            },
            start..end,
        ));
        from = end;
    }
    out
}

/// The scroll listeners `init_body` registers.
pub fn scroll_listeners(init_body: &str) -> Vec<ScrollListener> {
    listener_calls(init_body).into_iter().map(|(l, _)| l).collect()
}

/// `init_body` without the scroll listeners the renderer now replaces.
pub fn strip_scroll_listeners(init_body: &str) -> String {
    let mut out = init_body.to_string();
    for (_, range) in listener_calls(init_body).into_iter().rev() {
        out.replace_range(range, "");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_offset_and_progress_listeners() {
        let body = "{ super.initState(); _scroll.addListener(() => setState(() => _offset = _scroll.offset)); feed.addListener(() { setState(() { p = feed.offset / feed.position.maxScrollExtent; }); }); }";
        let found = scroll_listeners(body);
        assert_eq!(
            found,
            vec![
                ScrollListener {
                    controller: "_scroll".into(),
                    field: "_offset".into(),
                    progress: false
                },
                ScrollListener { controller: "feed".into(), field: "p".into(), progress: true },
            ]
        );
        assert_eq!(found[0].hook_line(), "  const _offset = useScrollOffset('scroll');");
        assert_eq!(
            strip_scroll_listeners(body).split_whitespace().collect::<Vec<_>>(),
            ["{", "super.initState();", "}"]
        );
    }

    #[test]
    fn ignores_listeners_that_transform_the_offset() {
        assert!(
            scroll_listeners("c.addListener(() => setState(() => y = c.offset * 2));").is_empty()
        );
        assert!(scroll_listeners("c.addListener(() => setState(() => y += c.offset));").is_empty());
        assert!(scroll_listeners("c.addListener(() => print(c.offset));").is_empty());
    }

    const SRC: &str = r#"
import 'package:flutter/material.dart';

class FeedScreen extends StatefulWidget {
  const FeedScreen({super.key});
  @override
  State<FeedScreen> createState() => _FeedScreenState();
}

class _FeedScreenState extends State<FeedScreen> {
  final _scroll = ScrollController();
  double _offset = 0;

  @override
  void initState() {
    super.initState();
    _scroll.addListener(() => setState(() => _offset = _scroll.offset));
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        Opacity(
          opacity: (1 - _offset / 200).clamp(0.0, 1.0),
          child: const Text('Header'),
        ),
        Expanded(
          child: ListView(
            controller: _scroll,
            children: const [Text('a'), Text('b')],
          ),
        ),
      ],
    );
  }
}
"#;

    #[test]
    fn listener_lowers_to_a_scroll_offset_key() {
        use layout_rust_proto::{UINodeView, UIScreen};
        use protobuf::Parse;
        use std::path::Path;
        let opts = crate::DartCompileOptions::default();
        let mut sink = crate::diag::DartDiagnosticSink::new();
        let tsx = crate::transpile_dart_str_to_tsx(SRC, Path::new("feed.dart"), &opts, &mut sink)
            .expect("transpiles")
            .tsx_source;
        assert!(tsx.contains("useScrollOffset('scroll')"), "{tsx}");
        assert!(!tsx.contains("addListener"), "{tsx}");
        let bytes = crate::compile_dart_str(SRC, Path::new("feed.dart"), &opts, &mut sink)
            .expect("compiles");
        let screen = UIScreen::parse(&bytes).expect("parses");
        fn find(n: UINodeView<'_>) -> Option<UINodeView<'_>> {
            if !n.scroll_offset_key().is_empty() {
                return Some(n);
            }
            n.children().iter().find_map(find)
        }
        let node = find(screen.root()).expect("a scroll-linked node");
        assert_eq!(node.scroll_offset_key(), "_offset");
    }

    /// Whether compiling `header` above a `ScrollController`-linked list reports AE1106.
    fn header_is_ae1106(header: &str) -> bool {
        let src = SRC.replace(
            "Opacity(\n          opacity: (1 - _offset / 200).clamp(0.0, 1.0),\n          child: const Text('Header'),\n        ),",
            header,
        );
        assert_ne!(src, SRC, "the header placeholder moved");
        let mut sink = crate::diag::DartDiagnosticSink::new();
        let _ = crate::compile_dart_str(
            &src,
            std::path::Path::new("feed.dart"),
            &crate::DartCompileOptions::default(),
            &mut sink,
        );
        sink.diagnostics().iter().any(|d| d.code == "AE1106")
    }

    #[test]
    fn layout_and_text_that_read_scroll_state_are_ae1106() {
        for header in [
            "Padding(padding: EdgeInsets.all(_offset > 100 ? 8 : 16), child: const Text('H')),",
            "Text('Scrolled $_offset'),",
        ] {
            assert!(header_is_ae1106(header), "{header}");
        }
        for header in ["Opacity(opacity: _offset > 100 ? 0.5 : 1.0, child: const Text('H')),"] {
            assert!(!header_is_ae1106(header), "{header}");
        }
    }
}

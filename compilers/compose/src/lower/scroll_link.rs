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

//! Scroll-linked state (STATE_SEMANTICS.md §13). `val scrollState = rememberScrollState()`
//! lowers to `useScrollOffset('scrollState')` (see `state_hooks.rs`), and
//! `Modifier.verticalScroll(scrollState)` / `LazyColumn(state = listState)` give the scroll view
//! that id, so `scrollState.value` (or `listState.firstVisibleItemScrollOffset`) reads the offset
//! the renderer writes once per frame. Only paint-only bindings may read it (`AE1106`).

/// `hook_lines` without the `useScrollOffset` declarations nothing reads: a scroll state used only
/// to scroll (`Modifier.verticalScroll(state)`) needs no per-frame write.
pub fn used_hook_lines(hook_lines: &[String], derived: &[String], jsx: &[String]) -> Vec<String> {
    let reads = |name: &str| {
        let used_in = |l: &String| {
            l.match_indices(name).any(|(i, _)| {
                let before = l[..i].chars().next_back();
                let after = l[i + name.len()..].chars().next();
                let ident = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
                !ident(before) && !ident(after)
            })
        };
        derived.iter().chain(jsx).any(used_in)
            || hook_lines.iter().filter(|l| !l.contains(&format!("const {name} ="))).any(used_in)
    };
    hook_lines
        .iter()
        .filter(|l| {
            let Some(rest) = l.trim_start().strip_prefix("const ") else { return true };
            let Some((name, init)) = rest.split_once(" = ") else { return true };
            !init.starts_with("useScrollOffset(") || reads(name)
        })
        .cloned()
        .collect()
}

/// `AE2002` for scroll APIs that have no declarative equivalent.
pub fn unsupported_scroll_api(callee: &str) -> Option<String> {
    let name = callee.rsplit('.').next().unwrap_or(callee);
    matches!(name, "exitUntilCollapsedScrollBehavior" | "enterAlwaysScrollBehavior").then(|| {
        format!(
            "`{name}` is not lowered: the collapsing app bar is driven by nested-scroll callbacks. \
             Read `scrollState.value` and fade or translate the header with \
             `Modifier.graphicsLayer {{ alpha = ...; translationY = ... }}` instead."
        )
    })
}

#[cfg(test)]
mod tests {
    use crate::{
        compile_compose_str, transpile_compose_str_to_tsx, ComposeCompileOptions,
        ComposeDiagnosticSink,
    };
    use layout_rust_proto::UIScreen;
    use protobuf::Parse;
    use std::path::Path;

    const SRC: &str = r#"
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha

@Composable
fun Feed() {
    val scrollState = rememberScrollState()
    Column {
        Text("Header", modifier = Modifier.alpha(1f - scrollState.value / 300f))
        Column(modifier = Modifier.verticalScroll(scrollState)) {
            Text("a")
            Text("b")
        }
    }
}
"#;

    #[test]
    fn unread_scroll_offsets_are_not_declared() {
        let hooks = vec![
            "  const aOffset = useScrollOffset('a');".to_string(),
            "  const bOffset = useScrollOffset('b');".to_string(),
            "  const [n, setN] = useState(0);".to_string(),
        ];
        let jsx = vec!["<Text style={{opacity: 1 - aOffset / 100}}>{n}</Text>".to_string()];
        assert_eq!(
            super::used_hook_lines(&hooks, &[], &jsx),
            vec![hooks[0].clone(), hooks[2].clone()]
        );
    }

    /// Whether compiling `header` above a `verticalScroll(scrollState)` column reports AE1106.
    fn header_is_ae1106(header: &str) -> bool {
        let src = format!(
            r#"
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.unit.dp

@Composable
fun Feed() {{
    val scrollState = rememberScrollState()
    var n by remember {{ mutableIntStateOf(0) }}
    Column {{
        {header}
        Column(modifier = Modifier.verticalScroll(scrollState)) {{
            Text("a")
        }}
    }}
}}
"#
        );
        let mut sink = ComposeDiagnosticSink::new();
        let _ = compile_compose_str(
            &src,
            Path::new("Feed.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        );
        sink.diagnostics().iter().any(|d| d.code == "AE1106")
    }

    #[test]
    fn layout_text_and_flags_that_read_scroll_state_are_ae1106() {
        for header in [
            r#"Text("Header", modifier = Modifier.padding((scrollState.value / 10).dp))"#,
            r#"Text("Scrolled ${scrollState.value}")"#,
            r#"Button(onClick = { n++ }, enabled = scrollState.value < 100) { Text("Top") }"#,
        ] {
            assert!(header_is_ae1106(header), "{header}");
        }
        for header in [
            r#"Text("Header", modifier = Modifier.alpha(1f - scrollState.value / 300f))"#,
            r#"Button(onClick = { n++ }, enabled = n < 3) { Text("Top $n") }"#,
        ] {
            assert!(!header_is_ae1106(header), "{header}");
        }
    }

    #[test]
    fn collapsing_scroll_behaviors_are_warnings() {
        assert!(super::unsupported_scroll_api(
            "TopAppBarDefaults.exitUntilCollapsedScrollBehavior"
        )
        .is_some());
        assert!(super::unsupported_scroll_api("rememberScrollState").is_none());
    }

    #[test]
    fn scroll_state_value_lowers_to_a_scroll_offset_key() {
        let opts = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let tsx = transpile_compose_str_to_tsx(SRC, Path::new("Feed.kt"), &opts, &mut sink)
            .expect("transpiles")
            .tsx_source;
        assert!(tsx.contains("useScrollOffset('scrollState')"), "{tsx}");
        let pb =
            compile_compose_str(SRC, Path::new("Feed.kt"), &opts, &mut sink).expect("compiles");
        let screen = UIScreen::parse(&pb).expect("parses");
        fn find<'a>(
            n: layout_rust_proto::UINodeView<'a>,
        ) -> Option<layout_rust_proto::UINodeView<'a>> {
            if !n.scroll_offset_key().is_empty() {
                return Some(n);
            }
            n.children().iter().find_map(find)
        }
        let node = find(screen.root()).expect("a scroll-linked node");
        assert_eq!(node.scroll_offset_key(), "scrollStateOffset");
    }
}

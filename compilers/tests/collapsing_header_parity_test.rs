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

//! Cross-dialect parity of the collapsing header (STATE_SEMANTICS.md §13): the same inbox, authored
//! as `<CollapsingHeader>` (TSX), a Compose `LargeTopAppBar` with an exit-until-collapsed scroll
//! behavior, a SwiftUI large navigation title and a Flutter `SliverAppBar.large`
//! (`testdata/collapsing_header/`), lowers to the same header: the variant and behavior, a title
//! then one action in the header, and a vertical scroll view of the three messages. `snap` is not
//! compared: Flutter's sliver bars do not snap unless floating, so its fixture lowers `snap: false`
//! while the others keep the platform default.

use layout_rust_proto::{NodeType, UINodeView, UIScreen};
use protobuf::Parse;
use std::path::Path;

const TSX: &str = include_str!("testdata/collapsing_header/Inbox.tsx");
const KT: &str = include_str!("testdata/collapsing_header/Inbox.kt");
const SWIFT: &str = include_str!("testdata/collapsing_header/Inbox.swift");
const DART: &str = include_str!("testdata/collapsing_header/inbox.dart");

/// The text of `n` or its first descendant with text.
fn text_of(n: UINodeView<'_>) -> String {
    if !n.text_value().is_empty() {
        return n.text_value().to_str().unwrap_or("").to_string();
    }
    n.children().iter().map(text_of).find(|t| !t.is_empty()).unwrap_or_default()
}

/// The collapsing header's shape, as a comparable string.
fn projection(bytes: &[u8]) -> String {
    let screen = UIScreen::parse(bytes).expect("UIScreen");
    fn find<'a>(n: UINodeView<'a>) -> Option<UINodeView<'a>> {
        if n.has_collapsing_header() {
            return Some(n);
        }
        n.children().iter().find_map(find)
    }
    let node = find(screen.root()).expect("a collapsing header");
    let cfg = node.collapsing_header();
    let kids: Vec<UINodeView<'_>> = node.children().iter().collect();
    assert_eq!(kids.len(), 2, "a header and a scroll view");
    let header: Vec<String> = kids[0].children().iter().map(text_of).collect();
    let scroll = kids[1];
    fn rows(n: UINodeView<'_>, out: &mut Vec<String>) {
        if n.r#type() == NodeType::Text && !n.text_value().is_empty() {
            out.push(n.text_value().to_str().unwrap_or("").to_string());
        }
        for c in n.children() {
            rows(c, out);
        }
    }
    let mut messages = Vec::new();
    rows(scroll, &mut messages);
    format!(
        "variant={:?} behavior={:?} leading={} header={header:?} scroll={:?} rows={}",
        cfg.variant(),
        cfg.behavior(),
        cfg.leading(),
        scroll.r#type(),
        messages.len(),
    )
}

fn tsx() -> Vec<u8> {
    aether_compiler::compile_str(TSX).expect("tsx compiles")
}

fn kt() -> Vec<u8> {
    let mut sink = aether_compose_compiler::diag::ComposeDiagnosticSink::new();
    aether_compose_compiler::compile_compose_str(
        KT,
        Path::new("Inbox.kt"),
        &aether_compose_compiler::ComposeCompileOptions::default(),
        &mut sink,
    )
    .unwrap_or_else(|e| panic!("kt compiles: {e:?} {:?}", sink.diagnostics()))
}

fn swift() -> Vec<u8> {
    let mut sink = aether_swift_compiler::diag::SwiftDiagnosticSink::new();
    aether_swift_compiler::compile_swift_str(
        SWIFT,
        Path::new("Inbox.swift"),
        &aether_swift_compiler::SwiftCompileOptions::default(),
        &mut sink,
    )
    .unwrap_or_else(|e| panic!("swift compiles: {e:?} {:?}", sink.diagnostics()))
}

fn dart() -> Vec<u8> {
    let mut sink = aether_flutter_compiler::diag::DartDiagnosticSink::new();
    aether_flutter_compiler::compile_dart_str(
        DART,
        Path::new("inbox.dart"),
        &aether_flutter_compiler::DartCompileOptions::default(),
        &mut sink,
    )
    .unwrap_or_else(|e| panic!("dart compiles: {e:?} {:?}", sink.diagnostics()))
}

#[test]
fn the_same_inbox_lowers_to_the_same_collapsing_header_in_every_dialect() {
    let reference = projection(&tsx());
    assert_eq!(
        reference,
        "variant=CollapsingHeaderVariant::Large behavior=CollapseBehavior::ExitUntilCollapsed \
         leading=false header=[\"Inbox\", \"Search\"] scroll=NodeType::ScrollView rows=3"
    );
    for (dialect, bytes) in [("compose", kt()), ("swiftui", swift()), ("flutter", dart())] {
        assert_eq!(projection(&bytes), reference, "{dialect}");
    }
}

#[test]
fn leading_slot_lowers_to_the_same_shape_in_every_dialect() {
    let tsx_src = r#"
import { AppBar, Button, CollapsingHeader, ScrollView, Text } from 'aether';
export default function Screen() {
  return (
    <CollapsingHeader variant="large" behavior="exitUntilCollapsed" leading>
      <AppBar>
        <Button>Back</Button>
        <Text>Inbox</Text>
        <Button>Search</Button>
      </AppBar>
      <ScrollView>
        <Text>a</Text>
      </ScrollView>
    </CollapsingHeader>
  );
}
"#;
    let kt_src = r#"
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.nestedscroll.nestedScroll

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Screen() {
    val scrollBehavior = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    Scaffold(
        modifier = Modifier.nestedScroll(scrollBehavior.nestedScrollConnection),
        topBar = {
            LargeTopAppBar(
                navigationIcon = { IconButton(onClick = {}) { Text("Back") } },
                title = { Text("Inbox") },
                actions = { IconButton(onClick = {}) { Text("Search") } },
                scrollBehavior = scrollBehavior,
            )
        },
    ) { padding ->
        LazyColumn {
            item { Text("a") }
        }
    }
}
"#;
    let swift_src = r#"
import SwiftUI

struct Screen: View {
    var body: some View {
        NavigationStack {
            ScrollView {
                VStack { Text("a") }
            }
            .navigationTitle("Inbox")
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Button("Back") { }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Search") { }
                }
            }
        }
    }
}
"#;
    let dart_src = r#"
import 'package:flutter/material.dart';

class Screen extends StatelessWidget {
  const Screen({super.key});
  @override
  Widget build(BuildContext context) {
    return CustomScrollView(
      slivers: [
        SliverAppBar.large(
          leading: TextButton(onPressed: () {}, child: const Text('Back')),
          title: const Text('Inbox'),
          actions: [TextButton(onPressed: () {}, child: const Text('Search'))],
        ),
        SliverList.list(children: const [Text('a')]),
      ],
    );
  }
}
"#;
    let reference = projection(&aether_compiler::compile_str(tsx_src).expect("tsx compiles"));
    assert_eq!(
        reference,
        "variant=CollapsingHeaderVariant::Large behavior=CollapseBehavior::ExitUntilCollapsed \
         leading=true header=[\"Back\", \"Inbox\", \"Search\"] scroll=NodeType::ScrollView rows=1"
    );
    let mut kt_sink = aether_compose_compiler::diag::ComposeDiagnosticSink::new();
    let kt_pb = aether_compose_compiler::compile_compose_str(
        kt_src,
        Path::new("Screen.kt"),
        &aether_compose_compiler::ComposeCompileOptions::default(),
        &mut kt_sink,
    )
    .expect("kt compiles");
    let mut swift_sink = aether_swift_compiler::diag::SwiftDiagnosticSink::new();
    let swift_pb = aether_swift_compiler::compile_swift_str(
        swift_src,
        Path::new("Screen.swift"),
        &aether_swift_compiler::SwiftCompileOptions::default(),
        &mut swift_sink,
    )
    .expect("swift compiles");
    let mut dart_sink = aether_flutter_compiler::diag::DartDiagnosticSink::new();
    let dart_pb = aether_flutter_compiler::compile_dart_str(
        dart_src,
        Path::new("screen.dart"),
        &aether_flutter_compiler::DartCompileOptions::default(),
        &mut dart_sink,
    )
    .expect("dart compiles");
    for (dialect, bytes) in [("compose", kt_pb), ("swiftui", swift_pb), ("flutter", dart_pb)] {
        assert_eq!(projection(&bytes), reference, "{dialect}");
    }
}

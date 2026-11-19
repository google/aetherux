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

//! Golden determinism, pure-Flutter idiom guardrails, and SSR/UIScreen checks
//! for all 18 Flutter routes (`00_overview_hub.dart` through `17_i18n.dart` +
//! `lazy_feed_item.dart`) and `apps/templates/blank/src/index.dart`.

use aether_flutter_compiler::diag::{DartCompilerProfile, DartDiagnosticSink};
use aether_flutter_compiler::{compile_dart_file, DartCompileOptions};
use layout_rust_proto::UIScreen;
use protobuf::Parse;
use std::path::{Path, PathBuf};

const FORBIDDEN_NON_FLUTTER_TOKENS: &[&str] = &[
    "BoxStyle(",
    "className:",
    "@StyleSheet",
    "SvgPicture(",
    "SvgPath(",
    "onDrag:",
    "preventDefault",
    "draggable:",
    "type: 'submit'",
    "expo_camera",
    "Trans(",
    "Aether.haptics",
    "Aether.dispatchAction",
    "Aether.serverAction",
    "Aether.updateEntity",
    "Aether.session",
    "Aether.storage",
    "Aether.navigate",
    "Aether.host",
    "Aether.share",
    "l10n.t(",
    "l10n.rich(",
    "l10n.formatNumber",
    "l10n.changeLocale",
    "disabled:",
    "TextDirection.auto",
    "SegmentedControl(",
    "DatePicker(",
    "GaugeIndicator(",
    "TableHeaderCell(",
    "CameraPreview(",
    "refetch()",
];

/// Blanks out the contents of single-line string literals so prose inside lesson copy (which
/// mirrors the JSX lesson text) does not trip the code-token checks.
fn strip_string_literal_contents(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut quote: Option<char> = None;
    let mut chars = src.chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                if c == '\\' {
                    chars.next();
                } else if c == q || c == '\n' {
                    quote = None;
                    out.push(c);
                }
            }
            None => {
                if c == '\'' || c == '"' {
                    quote = Some(c);
                }
                out.push(c);
            }
        }
    }
    out
}

fn assert_pure_idiomatic_flutter_source(path: &Path) {
    let src = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    let src = strip_string_literal_contents(&src);
    for token in FORBIDDEN_NON_FLUTTER_TOKENS {
        assert!(
            !src.contains(token),
            "found non-idiomatic Aether token `{token}` in {}",
            path.display()
        );
    }
}

fn locate_dir(env_var: &str, fallback_rel: &str, marker: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(rel) = std::env::var(env_var) {
        if let Ok(srcdir) = std::env::var("TEST_SRCDIR") {
            let base = Path::new(&srcdir);
            if let Ok(ws) = std::env::var("TEST_WORKSPACE") {
                candidates.push(base.join(&ws).join(&rel));
            }
            candidates.push(base.join(&rel));
            candidates.push(base.join("_main").join(&rel));
        }
        candidates.push(PathBuf::from(&rel));
    }
    candidates.push(PathBuf::from(fallback_rel));
    candidates.into_iter().find(|c| c.join(marker).exists())
}

const FLUTTER_ROUTES: &[&str] = &[
    "00_overview_hub",
    "01_layout_fundamentals",
    "02_interactive_states",
    "03_design_tokens_theming",
    "04_navigation_routing",
    "05_scroll_repeating_feeds",
    "06_gestures_animations",
    "07_vector_canvas",
    "08_rich_third_party_views",
    "09_todomvc",
    "10_device_integrations",
    "11_inpage_navigation",
    "12_streaming_ssr",
    "13_component_gallery",
    "14_offline",
    "15_async_resources",
    "16_entities",
    "17_i18n",
    "lazy_feed_item",
];

#[test]
fn compiles_all_18_flutter_routes_and_blank_template_deterministically_with_jsx_golden_parity() {
    let app_root = locate_dir("AETHER_APP_ROOT", "../../apps/aetherux", "aether_app_config.json")
        .expect("apps/aetherux must be present in runfiles");
    let blank_root =
        locate_dir("AETHER_TEMPLATE_ROOT", "../../apps/templates/blank", "aether_app_config.json")
            .expect("apps/templates/blank must be present in runfiles");
    let jsx_golden_root = locate_dir(
        "AETHER_JSX_GOLDEN_DIR",
        "../jsx/testdata/golden",
        "aetherux/jsx/00_overview_hub.pb",
    )
    .expect("compilers/jsx/testdata/golden must be present in runfiles");
    let dart_golden_root = locate_dir(
        "AETHER_DART_GOLDEN_DIR",
        "testdata/golden",
        "aetherux/flutter/00_overview_hub.pb",
    )
    .expect("compilers/flutter/testdata/golden must be present in runfiles");

    let update_goldens =
        std::env::var_os("AETHER_UPDATE_GOLDENS").is_some_and(|v| !v.is_empty() && v != "0");

    // Stage a hermetic workspace in TEST_TMPDIR containing ONLY `.dart` files,
    // `styles/`, `locales/`, `native_views/`, and `aether_app_config.json` — with
    // ZERO `src/jsx/` `.tsx` files present on disk.
    let tmp_base = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("aether_dart_golden_hermetic_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_base);
    let hermetic_app = tmp_base.join("aetherux");
    let src_root = hermetic_app.join("src");
    let flutter_dir = src_root.join("flutter");
    copy_dir_all(&app_root.join("src/flutter"), &flutter_dir);
    copy_dir_all(&app_root.join("src/styles"), &src_root.join("styles"));
    copy_dir_all(&app_root.join("src/native_views"), &src_root.join("native_views"));
    copy_dir_all(&app_root.join("locales"), &hermetic_app.join("locales"));
    std::fs::copy(
        app_root.join("aether_app_config.json"),
        hermetic_app.join("aether_app_config.json"),
    )
    .expect("copy aether_app_config.json");
    assert!(
        !src_root.join("jsx").exists(),
        "hermetic Dart test workspace must not contain src/jsx/"
    );

    for helper in ["global.dart", "tutorial_header.dart"] {
        assert_pure_idiomatic_flutter_source(&flutter_dir.join(helper));
    }

    for stem in FLUTTER_ROUTES {
        let dart_path = flutter_dir.join(format!("{stem}.dart"));
        assert!(dart_path.exists(), "missing Flutter route file: {}", dart_path.display());
        assert_pure_idiomatic_flutter_source(&dart_path);

        let opts = DartCompileOptions {
            profile: DartCompilerProfile::Parity,
            scripting: true,
            resolve_dir: Some(src_root.clone()),
            ..Default::default()
        };

        let mut sink1 = DartDiagnosticSink::new();
        let bytes1 = compile_dart_file(&dart_path, &opts, &mut sink1)
            .unwrap_or_else(|e| panic!("failed to compile {stem}.dart: {e}"));
        assert!(!sink1.has_errors(), "unexpected diagnostics on {stem}.dart: {}", sink1.to_text());

        // Compile a second time in the same process to verify determinism
        let mut sink2 = DartDiagnosticSink::new();
        let bytes2 = compile_dart_file(&dart_path, &opts, &mut sink2)
            .unwrap_or_else(|e| panic!("failed second compile of {stem}.dart: {e}"));
        assert_eq!(bytes1, bytes2, "{stem}.dart output is non-deterministic");

        let actual_screen = UIScreen::parse(&bytes1)
            .unwrap_or_else(|e| panic!("{stem}.dart produced invalid protobuf: {e}"));
        assert!(
            actual_screen.has_root() && !actual_screen.root().children().is_empty(),
            "{stem}.dart produced an empty root UINode"
        );

        let jsx_golden_path =
            jsx_golden_root.join("aetherux").join("jsx").join(format!("{stem}.pb"));
        let expected_bytes = std::fs::read(&jsx_golden_path).unwrap_or_else(|e| {
            panic!("failed to read JSX golden {}: {e}", jsx_golden_path.display())
        });
        let expected_screen = UIScreen::parse(&expected_bytes).expect("valid JSX golden pb");
        assert_eq!(
            actual_screen.title(),
            expected_screen.title(),
            "screen title mismatch between Flutter {stem}.dart and JSX golden {}",
            jsx_golden_path.display()
        );

        let dart_golden_path =
            dart_golden_root.join("aetherux").join("flutter").join(format!("{stem}.pb"));

        // Update mode writes the screen before comparing, so a changed route can be regenerated
        // (the comparison below would otherwise fail first and never write it).
        if update_goldens {
            if let Ok(out_dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
                let target = Path::new(&out_dir)
                    .join("golden")
                    .join("aetherux")
                    .join("flutter")
                    .join(format!("{stem}.pb"));
                if let Some(p) = target.parent() {
                    let _ = std::fs::create_dir_all(p);
                }
                std::fs::write(&target, &bytes1).expect("wrote undeclared golden");
            }
            continue;
        }

        let dart_golden_bytes = std::fs::read(&dart_golden_path).unwrap_or_else(|e| {
            panic!("failed to read Dart golden {}: {e}", dart_golden_path.display())
        });
        assert_eq!(
            bytes1,
            dart_golden_bytes,
            "byte-for-byte mismatch against Dart golden {}",
            dart_golden_path.display()
        );
    }

    // Also verify `apps/templates/blank/src/index.dart` against `testdata/golden/blank/index.pb`
    // in a hermetic dir without `.tsx`
    let hermetic_blank = tmp_base.join("blank");
    let blank_src = hermetic_blank.join("src");
    std::fs::create_dir_all(blank_src.join("components")).expect("create blank components dir");
    std::fs::copy(blank_root.join("src/index.dart"), blank_src.join("index.dart"))
        .expect("copy blank/src/index.dart");
    std::fs::copy(
        blank_root.join("src/components/greeting_card.dart"),
        blank_src.join("components/greeting_card.dart"),
    )
    .expect("copy blank/src/components/greeting_card.dart");
    std::fs::copy(
        blank_root.join("aether_app_config.json"),
        hermetic_blank.join("aether_app_config.json"),
    )
    .expect("copy blank aether_app_config.json");
    assert!(!blank_src.join("index.tsx").exists());
    assert!(!blank_src.join("components/GreetingCard.tsx").exists());
    assert_pure_idiomatic_flutter_source(&blank_src.join("index.dart"));
    assert_pure_idiomatic_flutter_source(&blank_src.join("components/greeting_card.dart"));

    let blank_index_dart = blank_src.join("index.dart");
    let blank_opts = DartCompileOptions {
        profile: DartCompilerProfile::Parity,
        scripting: true,
        resolve_dir: Some(blank_src),
        ..Default::default()
    };
    let mut blank_sink = DartDiagnosticSink::new();
    let blank_bytes = compile_dart_file(&blank_index_dart, &blank_opts, &mut blank_sink)
        .expect("blank/src/index.dart must compile cleanly");
    assert!(
        !blank_sink.has_errors(),
        "unexpected diagnostics on blank/src/index.dart: {}",
        blank_sink.to_text()
    );
    let blank_screen = UIScreen::parse(&blank_bytes).expect("valid blank/index.pb");
    assert!(!blank_screen.root().children().is_empty());
    let dart_blank_golden = dart_golden_root.join("blank/index.pb");
    if update_goldens {
        if let Ok(out_dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
            let target = Path::new(&out_dir).join("golden").join("blank/index.pb");
            if let Some(p) = target.parent() {
                let _ = std::fs::create_dir_all(p);
            }
            std::fs::write(&target, &blank_bytes).expect("wrote undeclared blank golden");
        }
        let _ = std::fs::remove_dir_all(&tmp_base);
        return;
    }
    let expected_blank_bytes =
        std::fs::read(&dart_blank_golden).expect("read testdata/golden/blank/index.pb");
    assert_eq!(
        blank_bytes,
        expected_blank_bytes,
        "blank/src/index.dart does not match {}",
        dart_blank_golden.display()
    );
    let _ = std::fs::remove_dir_all(&tmp_base);
}

fn copy_dir_all(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).expect("create_dir_all");
    for entry in std::fs::read_dir(src).expect("read_dir") {
        let entry = entry.expect("dir entry");
        let ty = entry.file_type().expect("file_type");
        let dst_path = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &dst_path);
        } else {
            std::fs::copy(entry.path(), dst_path).expect("copy file");
        }
    }
}

#[test]
fn compiles_arbitrary_custom_dart_screen_and_subcomponent_out_of_corpus() {
    let tmp_dir = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("aether_dart_custom_screen_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let widgets_dir = tmp_dir.join("widgets");
    std::fs::create_dir_all(&widgets_dir).expect("create widgets dir");

    std::fs::write(
        widgets_dir.join("status_pill.dart"),
        r#"
import 'package:flutter/material.dart';

class StatusPill extends StatelessWidget {
  const StatusPill({super.key, required this.label, this.tone = 'info'});
  final String label;
  final String tone;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
      child: Text('$tone: $label'),
    );
  }
}
"#,
    )
    .expect("write status_pill.dart");

    let screen_path = tmp_dir.join("checkout_flow.dart");
    std::fs::write(
        &screen_path,
        r#"
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/material.dart';
import 'widgets/status_pill.dart';

@Screen(title: 'Custom Checkout Flow', description: 'Out-of-corpus general compiler test')
class CheckoutFlowScreen extends StatefulWidget {
  const CheckoutFlowScreen({super.key});
  @override
  State<CheckoutFlowScreen> createState() => _CheckoutFlowScreenState();
}

class _CheckoutFlowScreenState extends State<CheckoutFlowScreen> {
  int quantity = 2;
  String promoCode = '';

  @override
  Widget build(BuildContext context) {
    final router = Navigator.of(context);
    final promoValid = promoCode != '' && RegExp(r'^[A-Z0-9]{4,8}$').hasMatch(promoCode);
    return Scaffold(
      body: Padding(
        padding: const EdgeInsets.all(20),
        child: Column(
          spacing: 12,
          children: [
            StatusPill(label: 'Items: $quantity', tone: promoValid ? 'valid' : 'pending'),
            TextField(
              decoration: const InputDecoration(hintText: 'Enter promo code'),
              onChanged: (val) => setState(() => promoCode = val),
            ),
            Row(
              spacing: 8,
              children: [
                ElevatedButton(
                  onPressed: () => setState(() => quantity += 1),
                  child: const Text('Add Item'),
                ),
                OutlinedButton(
                  onPressed: () => router.pushNamed('order_summary'),
                  child: const Text('Continue'),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
"#,
    )
    .expect("write checkout_flow.dart");

    let opts = DartCompileOptions {
        profile: DartCompilerProfile::Parity,
        scripting: true,
        resolve_dir: Some(tmp_dir.clone()),
        ..Default::default()
    };
    let mut sink = DartDiagnosticSink::new();
    let bytes = compile_dart_file(&screen_path, &opts, &mut sink)
        .expect("custom out-of-corpus Dart screen must compile");
    assert!(!sink.has_errors(), "unexpected diagnostics: {}", sink.to_text());

    let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
    assert_eq!(screen.title(), "Custom Checkout Flow");
    assert!(!screen.root().children().is_empty());
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn compiles_same_file_stateless_helper_widget_and_list_mutations_in_set_state() {
    let dart_src = r#"
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/material.dart';

class TrackRow extends StatelessWidget {
  const TrackRow({
    super.key,
    required this.title,
    required this.artist,
    this.isPlaying = false,
    required this.onSelect,
  });

  final String title;
  final String artist;
  final bool isPlaying;
  final VoidCallback onSelect;

  @override
  Widget build(BuildContext context) {
    return GestureDetector(
      onTap: onSelect,
      child: Row(
        spacing: 12,
        children: [
          Text(title),
          Text(artist),
        ],
      ),
    );
  }
}

@Screen(title: 'Dart Queue Eval')
class EvalComponent extends StatefulWidget {
  const EvalComponent({super.key});
  @override
  State<EvalComponent> createState() => _EvalComponentState();
}

class _EvalComponentState extends State<EvalComponent> {
  List<Map<String, dynamic>> tracks = const [
    {'id': 't1', 'title': 'Midnight City', 'artist': 'M83'},
    {'id': 't2', 'title': 'Starlight', 'artist': 'Muse'},
    {'id': 't3', 'title': 'Instant Crush', 'artist': 'Daft Punk'},
  ];
  String activeTrackId = 't1';

  @override
  Widget build(BuildContext context) {
    final nowPlaying = tracks.firstWhere(
      (t) => t['id'] == activeTrackId,
      orElse: () => tracks[0],
    );
    return Scaffold(
      body: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          spacing: 12,
          children: [
            Text('Now Playing: ${nowPlaying.title}'),
            TrackRow(
              title: tracks[0].title,
              artist: tracks[0].artist,
              isPlaying: tracks[0].id == activeTrackId,
              onSelect: () => setState(() => activeTrackId = tracks[0].id),
            ),
            ElevatedButton(
              onPressed: () {
                setState(() {
                  final next = List.of(tracks);
                  final tmp = next[0];
                  next[0] = next[1];
                  next[1] = tmp;
                  tracks = next;
                });
              },
              child: const Text('Swap Top 2'),
            ),
          ],
        ),
      ),
    );
  }
}
"#;
    let mut sink = DartDiagnosticSink::new();
    let bytes = aether_flutter_compiler::compile_dart_str(
        dart_src,
        Path::new("eval_component.dart"),
        &DartCompileOptions::default(),
        &mut sink,
    )
    .expect("eval_component.dart with same-file helper widget must compile cleanly");
    assert!(!sink.has_errors(), "unexpected diagnostics: {}", sink.to_text());
    let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
    assert_eq!(screen.title(), "Dart Queue Eval");
    assert!(!screen.root().children().is_empty());
    assert!(screen.initial_state().get("tracks").is_some());
}

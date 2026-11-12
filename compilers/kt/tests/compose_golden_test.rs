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

//! Golden determinism and out-of-corpus tests for all 18 Compose routes
//! (`00_overview_hub.kt` through `17_i18n.kt` + `lazy_feed_item.kt`) and
//! `apps/templates/blank/src/index.kt`.

use aether_compose_compiler::diag::{ComposeCompilerProfile, ComposeDiagnosticSink};
use aether_compose_compiler::{compile_compose_file, ComposeCompileOptions};
use layout_rust_proto::UIScreen;
use protobuf::Parse;
use std::path::{Path, PathBuf};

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

const COMPOSE_ROUTES: &[&str] = &[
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
fn compiles_all_18_compose_routes_and_blank_template_deterministically_without_disk_tsx() {
    let app_root = locate_dir("AETHER_APP_ROOT", "../../apps/aetherux", "aether_app_config.json")
        .expect("apps/aetherux must be present in runfiles");
    let blank_root =
        locate_dir("AETHER_TEMPLATE_ROOT", "../../apps/templates/blank", "aether_app_config.json")
            .expect("apps/templates/blank must be present in runfiles");

    // Stage a hermetic workspace in TEST_TMPDIR containing ONLY `.kt` files,
    // `styles/`, `locales/`, `native_views/`, and `aether_app_config.json` — with
    // ZERO `src/jsx/` `.tsx` files present on disk.
    let tmp_base = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("aether_compose_golden_hermetic_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_base);
    let hermetic_app = tmp_base.join("aetherux");
    let src_root = hermetic_app.join("src");
    let compose_dir = src_root.join("compose");
    copy_dir_all(&app_root.join("src/compose"), &compose_dir);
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
        "hermetic Compose test workspace must not contain src/jsx/"
    );

    for stem in COMPOSE_ROUTES {
        let kt_path = compose_dir.join(format!("{stem}.kt"));
        assert!(kt_path.exists(), "missing Compose route file: {}", kt_path.display());

        let opts = ComposeCompileOptions {
            profile: ComposeCompilerProfile::Parity,
            scripting: true,
            resolve_dir: Some(src_root.clone()),
            ..Default::default()
        };

        let mut sink1 = ComposeDiagnosticSink::new();
        let bytes1 = compile_compose_file(&kt_path, &opts, &mut sink1)
            .unwrap_or_else(|e| panic!("failed to compile {stem}.kt: {e}"));
        assert!(!sink1.has_errors(), "unexpected diagnostics on {stem}.kt: {}", sink1.to_text());

        // Compile a second time in the same process to verify determinism
        let mut sink2 = ComposeDiagnosticSink::new();
        let bytes2 = compile_compose_file(&kt_path, &opts, &mut sink2)
            .unwrap_or_else(|e| panic!("failed second compile of {stem}.kt: {e}"));
        assert_eq!(bytes1, bytes2, "{stem}.kt output is non-deterministic");

        let actual_screen = UIScreen::parse(&bytes1)
            .unwrap_or_else(|e| panic!("{stem}.kt produced invalid protobuf: {e}"));
        assert!(actual_screen.has_root(), "{stem}.kt must produce a non-empty root UINode");
    }

    // Also verify `apps/templates/blank/src/index.kt` in a hermetic dir without `.tsx`
    let hermetic_blank = tmp_base.join("blank");
    let blank_src = hermetic_blank.join("src");
    std::fs::create_dir_all(blank_src.join("components")).expect("create blank components dir");
    std::fs::copy(blank_root.join("src/index.kt"), blank_src.join("index.kt"))
        .expect("copy blank/src/index.kt");
    std::fs::copy(
        blank_root.join("src/components/GreetingCard.kt"),
        blank_src.join("components/GreetingCard.kt"),
    )
    .expect("copy blank/src/components/GreetingCard.kt");
    std::fs::copy(
        blank_root.join("aether_app_config.json"),
        hermetic_blank.join("aether_app_config.json"),
    )
    .expect("copy blank aether_app_config.json");
    assert!(!blank_src.join("index.tsx").exists());
    assert!(!blank_src.join("components/GreetingCard.tsx").exists());

    let blank_index_kt = blank_src.join("index.kt");
    let blank_opts = ComposeCompileOptions {
        profile: ComposeCompilerProfile::Parity,
        scripting: true,
        resolve_dir: Some(blank_src),
        ..Default::default()
    };
    let mut blank_sink = ComposeDiagnosticSink::new();
    let blank_bytes = compile_compose_file(&blank_index_kt, &blank_opts, &mut blank_sink)
        .expect("blank/src/index.kt must compile cleanly");
    let blank_screen = UIScreen::parse(&blank_bytes).expect("valid blank/index.pb");
    assert!(blank_screen.has_root());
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
fn compiles_arbitrary_custom_compose_screen_and_subcomponent_out_of_corpus() {
    let tmp_dir = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("aether_compose_custom_screen_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let components_dir = tmp_dir.join("components");
    std::fs::create_dir_all(&components_dir).expect("create components dir");

    std::fs::write(
        components_dir.join("StatusPill.kt"),
        r#"
package custom.components

import androidx.compose.runtime.Composable
import com.google.aetherux.dsl.*

@Composable
fun StatusPill(label: String, tone: String = "info") {
  Box(modifier = Modifier.paddingHorizontal(10.dp).paddingVertical(4.dp)) {
    Text(text = "$tone: $label")
  }
}
"#,
    )
    .expect("write StatusPill.kt");

    let screen_path = tmp_dir.join("CheckoutFlow.kt");
    std::fs::write(
        &screen_path,
        r#"
package custom

import androidx.compose.runtime.*
import com.google.aetherux.dsl.*
import custom.components.StatusPill

@Screen(title = "Custom Compose Checkout", description = "Out-of-corpus general compiler test")
@Composable
fun CheckoutFlowScreen() {
  var quantity by remember { mutableStateOf(2) }
  var promoCode by remember { mutableStateOf("") }
  val router = rememberRouter()
  val promoRegex = remember { Regex("^[A-Z0-9]{4,8}$") }
  val promoValid = promoCode.isNotEmpty() && promoCode.matches(promoRegex)

  Column(modifier = Modifier.padding(20.dp).gap(12.dp)) {
    StatusPill(label = "Items: $quantity", tone = if (promoValid) "valid" else "pending")
    TextField(
      value = promoCode,
      placeholder = "Enter promo code",
      onValueChange = { promoCode = it },
    )
    Row(modifier = Modifier.gap(8.dp)) {
      Button(onClick = { quantity += 1 }) {
        Text("Add Item")
      }
      Button(variant = "outline", onClick = { router.navigate("order_summary") }) {
        Text("Continue")
      }
    }
  }
}
"#,
    )
    .expect("write CheckoutFlow.kt");

    let opts = ComposeCompileOptions {
        profile: ComposeCompilerProfile::Parity,
        scripting: true,
        resolve_dir: Some(tmp_dir.clone()),
        ..Default::default()
    };
    let mut sink = ComposeDiagnosticSink::new();
    let bytes = compile_compose_file(&screen_path, &opts, &mut sink)
        .expect("custom out-of-corpus Compose screen must compile");
    assert!(!sink.has_errors(), "unexpected diagnostics: {}", sink.to_text());

    let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
    assert_eq!(screen.title().to_str().unwrap(), "Custom Compose Checkout");
    assert!(!screen.root().children().is_empty());
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn compiles_brownfield_queue_bugfix_starter_with_helper_inlining_and_list_concat() {
    let starter_kt = r#"
package com.google.aetherux.evals.aether_kt

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.google.aetherux.dsl.*

data class TrackItem(
  val id: String,
  val title: String,
  val artist: String,
  val duration: String,
)

@Composable
private fun TrackRow(
  track: TrackItem,
  index: Int,
  totalCount: Int,
  isPlaying: Boolean,
  onSelect: () -> Unit,
  onMoveUp: () -> Unit,
  onMoveDown: () -> Unit,
) {
  Row(
    modifier = Modifier
      .fillMaxWidth()
      .padding(horizontal = 14.dp, vertical = 10.dp)
      .background(if (isPlaying) AetherTheme.colors.primaryMuted else AetherTheme.colors.surface)
      .borderRadius(10.dp)
      .border(1.dp, if (isPlaying) AetherTheme.colors.primary else AetherTheme.colors.border),
    horizontalArrangement = Arrangement.SpaceBetween,
    verticalAlignment = Alignment.CenterVertically,
  ) {
    Row(
      modifier = Modifier.gap(12.dp).clickable { onSelect() },
      verticalAlignment = Alignment.CenterVertically,
    ) {
      Text(
        text = "${index + 1}",
        fontSize = 13.sp,
        fontWeight = "700",
        color = if (isPlaying) AetherTheme.colors.primary else AetherTheme.colors.textMuted,
      )
      Column(modifier = Modifier.gap(2.dp)) {
        Text(
          text = track.title,
          debugId = "track_title_$index",
          fontSize = 14.sp,
          fontWeight = "600",
          color = AetherTheme.colors.text,
        )
        Text(text = "${track.artist} • ${track.duration}", fontSize = 12.sp, color = AetherTheme.colors.textMuted)
      }
    }
    FlowRow(modifier = Modifier.gap(6.dp)) {
      Button(
        text = "Up",
        debugId = "move_up_$index",
        disabled = index == 0,
        onClick = onMoveUp,
      )
      Button(
        text = "Down",
        debugId = "move_down_$index",
        disabled = index >= totalCount - 1,
        onClick = onMoveDown,
      )
    }
  }
}

@Screen(id = "eval_component", title = "Up Next Queue")
@Composable
fun EvalComponent() {
  var tracks by remember {
    mutableStateOf(
      listOf(
        TrackItem(id = "t1", title = "Midnight City", artist = "M83", duration = "4:03"),
        TrackItem(id = "t2", title = "Starlight", artist = "Muse", duration = "3:59"),
        TrackItem(id = "t3", title = "Instant Crush", artist = "Daft Punk", duration = "5:37"),
      )
    )
  }
  var activeTrackId by remember { mutableStateOf("t1") }
  val nowPlaying = tracks.find { it.id == activeTrackId } ?: tracks[0]

  Column(
    modifier = Modifier.fillMaxSize().background(AetherTheme.colors.background).padding(20.dp).gap(16.dp)
  ) {
    Card(
      modifier = Modifier.fillMaxWidth().padding(16.dp).background(AetherTheme.colors.surface).borderRadius(12.dp)
    ) {
      Text(text = "NOW PLAYING", fontSize = 11.sp, fontWeight = "700", color = AetherTheme.colors.primary)
      Text(text = nowPlaying.title, debugId = "now_playing_title", fontSize = 18.sp, fontWeight = "700")
    }
    Column(modifier = Modifier.fillMaxWidth().gap(8.dp)) {
      for (slot in 0 until 3) {
        val track = tracks[slot]
        TrackRow(
          track = track,
          index = slot,
          totalCount = tracks.size,
          isPlaying = track.id == activeTrackId,
          onSelect = { activeTrackId = track.id },
          onMoveUp = {
            if (slot > 0) {
              tracks = tracks.slice(0, slot - 1) + listOf(tracks[slot], tracks[slot - 1]) + tracks.slice(slot + 1, tracks.size)
            }
          },
          onMoveDown = {
            if (slot < tracks.size - 1) {
              tracks = tracks.slice(0, slot) + listOf(tracks[slot + 1], tracks[slot]) + tracks.slice(slot + 2, tracks.size)
            }
          },
        )
      }
    }
  }
}
"#;
    let mut sink = ComposeDiagnosticSink::new();
    let bytes = aether_compose_compiler::compile_compose_str(
        starter_kt,
        Path::new("starter_aether.kt"),
        &ComposeCompileOptions::default(),
        &mut sink,
    )
    .expect("starter_aether.kt must compile cleanly");
    assert!(!sink.has_errors(), "unexpected errors: {}", sink.to_text());
    let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
    assert_eq!(screen.title().to_str().unwrap(), "Up Next Queue");
    assert!(screen.initial_state().get("tracks").is_some());
    assert!(screen.initial_state().get("activeTrackId").is_some());
}

#[test]
fn compiles_llm_codegen_patterns_helpers_slots_mutable_lists_and_action_guards() {
    let kt_src = r##"
package com.google.aetherux.evals.aether_kt

import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

fun fmtScore(pts: Int, bonus: Int = 0): String {
  val total = pts + bonus
  if (total >= 100) return "S ($total)"
  return "A ($total)"
}

@Composable
fun SectionFrame(
  title: String,
  prevPath: String? = null,
  modifier: Modifier = Modifier,
  content: @Composable () -> Unit,
) {
  Column(modifier = modifier.padding(12.dp).gap(8.dp)) {
    Row(modifier = Modifier.fillMaxWidth()) {
      if (prevPath != null) {
        Text(text = "Back to $prevPath")
      }
      Text(text = title, fontWeight = "700")
    }
    content()
  }
}

@Screen(id = "eval_component", title = "LLM CodeGen Patterns")
@Composable
fun EvalComponent() {
  val viewportW by rememberSystemState("viewportWidth")
  var scores by remember { mutableStateOf(listOf(80, 95, 110)) }
  var tags by remember { mutableStateOf(listOf("alpha", "beta")) }
  var newTag by remember { mutableStateOf("") }
  var selectedIdx by remember { mutableStateOf(0) }

  val clearDraft = {
    newTag = ""
    selectedIdx = 0
  }

  Column(modifier = Modifier.fillMaxSize().padding(16.dp).gap(12.dp)) {
    SectionFrame(title = "Leaderboard ($viewportW px)", prevPath = "home", modifier = Modifier.fillMaxWidth()) {
      Text(text = "Top: ${fmtScore(scores.getOrElse(selectedIdx) { 0 }, 10)}")
      Row(modifier = Modifier.gap(6.dp)) {
        scores.mapIndexed { idx, sc ->
          Badge(
            key = idx,
            text = "#${idx + 1}: ${fmtScore(sc)}",
            onClick = { selectedIdx = idx },
          )
        }
      }
    }
    Row(modifier = Modifier.gap(8.dp)) {
      Button(
        text = "Swap Top 2",
        onClick = {
          val next = scores.toMutableList()
          val tmp = next[0]
          next[0] = next[1]
          next[1] = tmp
          scores = next
        },
      )
      Button(
        text = "Add Tag",
        onClick = {
          if (newTag.trim() == "") return@Button
          tags = tags + newTag.trim()
          clearDraft()
        },
      )
    }
  }
}
"##;
    let mut sink = ComposeDiagnosticSink::new();
    let bytes = aether_compose_compiler::compile_compose_str(
        kt_src,
        Path::new("EvalComponent.kt"),
        &ComposeCompileOptions::default(),
        &mut sink,
    )
    .expect("EvalComponent.kt with LLM CodeGen patterns must compile cleanly");
    assert!(!sink.has_errors(), "unexpected errors: {}", sink.to_text());
    let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
    assert_eq!(screen.title().to_str().unwrap(), "LLM CodeGen Patterns");
    assert!(!screen.root().children().is_empty());
    assert!(screen.initial_state().get("scores").is_some());
}

#[test]
fn compiles_exact_eval_brownfield_queue_bugfix_starter_with_queue_row_slot() {
    let starter_src = r#"
package com.example.aether.evals

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun EvalComponent() {
  var tracks by remember {
    mutableStateOf(
      listOf(
        mapOf("id" to 1, "title" to "Rust WASM Signals", "category" to "Tech", "duration" to 8),
        mapOf("id" to 2, "title" to "Lo-Fi Coding Beats", "category" to "Music", "duration" to 6),
        mapOf("id" to 3, "title" to "Skia Text Layout", "category" to "Tech", "duration" to 9),
        mapOf("id" to 4, "title" to "Synthwave Mix", "category" to "Music", "duration" to 5),
      )
    )
  }
  var pinnedByIndex by remember { mutableStateOf(listOf(false, false, false, false, false)) }
  var selectedCat by remember { mutableStateOf(0) }
  var addedSuggested by remember { mutableStateOf(false) }

  val visibleTracks = tracks
  val summaryText = "4 tracks · 28m"

  Column(
    debugId = "queue_root",
    verticalArrangement = Arrangement.spacedBy(12.dp),
    modifier = Modifier.width(320.dp).height(376.dp).background(Color(0xFF0F172A)).padding(16.dp),
  ) {
    Row(
      debugId = "header_row",
      horizontalArrangement = Arrangement.SpaceBetween,
      verticalAlignment = Alignment.CenterVertically,
      modifier = Modifier.width(288.dp).height(24.dp),
    ) {
      Text(text = "Up Next Queue", fontSize = 16.sp, lineHeight = 20.sp, fontWeight = "bold", color = Color(0xFFF8FAFC))
      Text(text = summaryText, fontSize = 12.sp, lineHeight = 16.sp, fontWeight = "bold", color = Color(0xFF38BDF8))
    }
    Column(
      debugId = "queue_list",
      verticalArrangement = Arrangement.spacedBy(8.dp),
      modifier = Modifier.width(288.dp).height(220.dp),
    ) {
      If(visibleTracks.size > 0) { QueueRowSlot(0) }
      If(visibleTracks.size > 1) { QueueRowSlot(1) }
      If(visibleTracks.size > 2) { QueueRowSlot(2) }
      If(visibleTracks.size > 3) { QueueRowSlot(3) }
      If(visibleTracks.size > 4) { QueueRowSlot(4) }
    }
    Box(
      debugId = "add_suggested_btn",
      contentAlignment = Alignment.Center,
      modifier =
        Modifier.display("flex")
          .width(288.dp)
          .height(36.dp)
          .cornerRadius(10.dp)
          .background(if (addedSuggested) Color(0xFF1E293B) else Color(0xFF2563EB))
          .clickable {
            tracks =
              if (!addedSuggested) {
                tracks +
                  listOf(
                    mapOf(
                      "id" to 5,
                      "title" to "Zero-Copy Arena",
                      "category" to "Tech",
                      "duration" to 7,
                    )
                  )
              } else {
                tracks
              }
            addedSuggested = true
          },
    ) {
      Text(
        text = if (addedSuggested) "Suggested Track Added" else "+ Add Suggested Track (7m)",
        fontSize = 13.sp,
        lineHeight = 18.sp,
        fontWeight = "bold",
        color = if (addedSuggested) Color(0xFF64748B) else Color(0xFFFFFFFF),
      )
    }
  }
}

@Composable
fun QueueRowSlot(slot: Int) {
  Row(
    horizontalArrangement = Arrangement.spacedBy(8.dp),
    verticalAlignment = Alignment.CenterVertically,
    modifier =
      Modifier.width(288.dp)
        .height(48.dp)
        .cornerRadius(10.dp)
        .background(if (pinnedByIndex[slot]) Color(0xFF1E3A5F) else Color(0xFF1E293B))
        .border(1.dp, if (pinnedByIndex[slot]) Color(0xFF38BDF8) else Color(0xFF334155))
        .padding(horizontal = 10.dp),
  ) {
    Box(
      contentAlignment = Alignment.Center,
      modifier =
        Modifier.display("flex")
          .size(28.dp)
          .cornerRadius(6.dp)
          .background(if (pinnedByIndex[slot]) Color(0xFFFACC15) else Color(0xFF334155))
          .clickable {
            pinnedByIndex =
              listOf(
                if (slot == 0) !pinnedByIndex[0] else pinnedByIndex[0],
                if (slot == 1) !pinnedByIndex[1] else pinnedByIndex[1],
                if (slot == 2) !pinnedByIndex[2] else pinnedByIndex[2],
                if (slot == 3) !pinnedByIndex[3] else pinnedByIndex[3],
                if (slot == 4) !pinnedByIndex[4] else pinnedByIndex[4],
              )
          },
    ) {
      Text(text = "PIN", fontSize = 10.sp, lineHeight = 12.sp, fontWeight = "bold")
    }
    Column(verticalArrangement = Arrangement.spacedBy(2.dp), modifier = Modifier.weight(1f)) {
      Text(text = visibleTracks[slot].title, fontSize = 13.sp, lineHeight = 16.sp, fontWeight = "bold")
      Text(text = "${visibleTracks[slot].category} · ${visibleTracks[slot].duration}m", fontSize = 11.sp)
    }
    Box(
      contentAlignment = Alignment.Center,
      modifier =
        Modifier.display("flex")
          .size(28.dp)
          .cornerRadius(6.dp)
          .background(Color(0xFF334155))
          .clickable {
            tracks =
              if (slot > 0) {
                tracks.slice(0, slot - 1) +
                  listOf(tracks[slot], tracks[slot - 1]) +
                  tracks.slice(slot + 1, tracks.size)
              } else {
                tracks
              }
          },
    ) {
      Text(text = "UP", fontSize = 10.sp, lineHeight = 12.sp, fontWeight = "bold")
    }
    Box(
      contentAlignment = Alignment.Center,
      modifier =
        Modifier.display("flex")
          .size(28.dp)
          .cornerRadius(6.dp)
          .background(Color(0xFF451A24))
          .clickable {
            val targetId = visibleTracks[slot].id
            tracks = tracks.filter { t -> t.id != targetId }
          },
    ) {
      Text(text = "DEL", fontSize = 10.sp, lineHeight = 12.sp, fontWeight = "bold")
    }
  }
}
"#;
    let mut sink = ComposeDiagnosticSink::new();
    let bytes = aether_compose_compiler::compile_compose_str(
        starter_src,
        Path::new("starter_aether.kt"),
        &ComposeCompileOptions::default(),
        &mut sink,
    )
    .expect("exact starter_aether.kt with QueueRowSlot must compile cleanly");
    assert!(!sink.has_errors(), "unexpected errors: {}", sink.to_text());
    let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
    assert!(!screen.root().children().is_empty());
}

#[test]
fn compiles_r1_eval_regression_patterns_cleanly() {
    let cases: &[(&str, &str)] = &[
        (
            "early_return_and_dynamic_loops.kt",
            r#"
package demo.compose
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Composable
fun EarlyReturnAndDynamicLoopsScreen() {
  var isOpen by remember { mutableStateOf(true) }
  var watchLater by remember { mutableStateOf(true) }
  var currentNum by remember { mutableStateOf(5) }
  var display by remember { mutableStateOf("0") }
  var total by remember { mutableStateOf(0) }

  if (!isOpen) {
    Text(text = "Closed Sheet", modifier = Modifier.id("closed_banner"))
    return
  }

  val selectedNames = mutableListOf<String>()
  selectedNames.add("Base")
  if (watchLater) {
    selectedNames.add("Watch later")
  }

  Column(modifier = Modifier.id("open_content")) {
    Text(
      text = selectedNames.joinToString(", "),
      modifier = Modifier.id("selected_summary"),
    )
    Box(
      modifier =
        Modifier.id("factorial_btn").clickable {
          var fact = 1
          for (i in 1..currentNum) {
            fact = fact * i
          }
          var downSum = 0
          for (k in currentNum downTo 1) {
            downSum = downSum + k
          }
          for (step in 0 until currentNum) {
            total = total + step
          }
          display = "$fact:$downSum"
        }
    )
  }
}
"#,
        ),
        (
            "grid_board_screen.kt",
            r#"
package demo.compose
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.google.aetherux.dsl.*

@Composable
fun GridBoardScreen() {
  var redCells by remember { mutableStateOf(listOf<Int>()) }
  var yellowCells by remember { mutableStateOf(listOf<Int>()) }
  var turn by remember { mutableStateOf(1) }
  var winner by remember { mutableStateOf(0) }

  Column {
    (0 until 3).forEach { r ->
      Row {
        for (c in 0..1) {
          Box(
            id = "cell_${r}_${c}",
            contentAlignment = Alignment.Center,
            modifier = Modifier.size(48.dp)
          ) {
            if (r < 2) {
              Box(
                id = "disc_${r}_${c}",
                modifier = Modifier.size(36.dp).align(Alignment.BottomEnd)
              )
            }
          }
        }
      }
    }
    repeat(2) { colIdx ->
      Button(
        id = "drop_$colIdx",
        text = "Drop",
        onClick = {
          val occupied = redCells + yellowCells
          val firstHit = occupied.indexOfFirst { it == colIdx }
          val r = if (firstHit < 0) 5 else 4
          val pos = r * 7 + colIdx
          val myCells = (if (turn == 1) redCells else yellowCells) + pos
          val won = myCells.contains(pos)
          if (turn == 1) {
            redCells = myCells
          } else {
            yellowCells = myCells
          }
          if (won) {
            winner = turn
          }
        }
      )
    }
  }
}
"#,
        ),
        (
            "r1_showcase_screen.kt",
            r#"
package com.example.app
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

fun formatWithCommas(value: Long): String {
  if (value < 0L) return "-" + formatWithCommas(-value)
  val s = value.toString()
  val sb = StringBuilder()
  val len = s.length
  for (i in 0 until len) {
    if (i > 0 && (len - i) % 3 == 0) {
      sb.append(',')
    }
    sb.append(s[i])
  }
  return sb.toString()
}

fun formatGreeting(nowStr: String): String {
  try {
    if (nowStr.length >= 10 && nowStr[4] == '-' && nowStr[7] == '-') {
      val date = java.time.LocalDate.parse(nowStr.substring(0, 10))
      val dayOfWeek = date.dayOfWeek.getDisplayName(java.time.format.TextStyle.FULL, java.util.Locale.US)
      val month = date.month.getDisplayName(java.time.format.TextStyle.FULL, java.util.Locale.US)
      return "Hello! Today is $dayOfWeek, $month ${date.dayOfMonth}."
    }
  } catch (e: Exception) {
  }
  return if (nowStr.startsWith("Hello!")) nowStr else "Hello! Today is $nowStr."
}

fun isValidPhone(phone: String): Boolean {
  if (phone.isBlank()) return false
  val digits = phone.filter { it.isDigit() }
  if (digits.length < 10 || digits.length > 15) return false
  val phoneRegex = Regex("^[+]?[(]?[0-9]{1,4}[)]?[-\\s./0-9]*$")
  return phoneRegex.matches(phone)
}

@Composable
fun R1ShowcaseScreen() {
  var balance by remember { mutableStateOf(123456L) }
  var nowIso by remember { mutableStateOf("2026-11-01T14:30:00Z") }
  var phone by remember { mutableStateOf("+1 (555) 234-5678") }

  Column(modifier = Modifier.id("root")) {
    Text(text = formatWithCommas(balance), modifier = Modifier.id("txt_currency"))
    Text(text = formatGreeting(nowIso), modifier = Modifier.id("txt_greeting"))
    Text(text = "${isValidPhone(phone)}", modifier = Modifier.id("txt_valid"))
  }
}
"#,
        ),
    ];

    for (name, src) in cases {
        let mut sink = ComposeDiagnosticSink::new();
        let bytes = aether_compose_compiler::compile_compose_str(
            src,
            Path::new(name),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e}\n{}", sink.to_text()));
        assert!(!sink.has_errors(), "unexpected errors in {name}: {}", sink.to_text());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root(), "{name} must have root node");
    }
}

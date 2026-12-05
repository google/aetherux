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

//! Step 1 equivalence diff (design doc §10.2): the style linker against today's mobile cascade
//! (`CoreStyleSheetResolver::apply_classes_to_node`, frozen in `legacy_cascade.rs` when the core
//! moved to the `StyleTable`) over every route golden, with the reference
//! app's real stylesheet.
//!
//! 1. With `LinkOptions::LEGACY` the linker must reproduce today's result for every node, in the
//!    base state and with hover or pressed active. This proves the linker's machinery.
//! 2. With `LinkOptions::CSS` every node that differs is attributed to the semantic changes
//!    (`LinkOptions::single_features`) that move it. The report lists them for review and is
//!    written to the test's undeclared outputs together with the full linker dump.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

mod legacy_cascade;
use legacy_cascade::{merge_layout_style, LegacyCascade};

use aether_client_core_shared::upb_node_tree::{strip_dev_marker, UpbNodeTree};
use aether_styles::dump::dump;
use aether_styles::{
    link_screen, link_tree, materialize, overlay, partition_routes, remap_style_ids,
    InteractionState, LinkOptions, LinkedNode, PartitionOptions, PartitionRoute, RuleIndex,
    TableBuilder,
};
use aether_web_ssr::css::build_global_style_bundle;
use aether_web_ssr::{AtomicStyleRegistry, CompilerProfile};
use layout_rust_proto::{LayoutResponse, LayoutStyle, StyleSheet, UINode, UINodeView};
use protobuf::{AsMut as _, AsView as _, Parse as _, Serialize as _};

fn runfile(suffix: &str) -> PathBuf {
    let mut candidates = vec![PathBuf::from(suffix)];
    if let Ok(srcdir) = std::env::var("TEST_SRCDIR") {
        let base = Path::new(&srcdir);
        if let Ok(ws) = std::env::var("TEST_WORKSPACE") {
            candidates.push(base.join(&ws).join(suffix));
        }
        candidates.push(base.join(suffix));
        if let Ok(entries) = std::fs::read_dir(base) {
            for entry in entries.flatten() {
                candidates.push(entry.path().join(suffix));
            }
        }
    }
    candidates
        .iter()
        .find(|c| c.exists())
        .cloned()
        .or_else(|| runfile_by_suffix(suffix).filter(|p| p.exists()))
        .unwrap_or_else(|| panic!("no runfile `{suffix}`; tried {candidates:?} and the manifest"))
}

/// The runfile for the project-relative `suffix`, wherever the project sits in the workspace:
/// under the project's runfiles directory, else the runfiles manifest entry whose path is `suffix`
/// or ends in `/{suffix}` (in the runfiles tree when that exists, else the entry's target). A
/// directory `suffix` resolves through any manifest entry under it.
fn runfile_by_suffix(suffix: &str) -> Option<PathBuf> {
    let srcdir = std::env::var_os("TEST_SRCDIR").map(PathBuf::from);
    // `file!()` is this source's path from the workspace root; less its project-relative path, it
    // locates the project in the runfiles tree.
    let project =
        file!().strip_suffix("compilers/styles/tests/equivalence_test.rs").unwrap_or_default();
    if let (Some(dir), Ok(ws)) = (&srcdir, std::env::var("TEST_WORKSPACE")) {
        let path = dir.join(ws).join(project).join(suffix);
        if path.exists() {
            return Some(path);
        }
    }
    let manifest = [
        std::env::var_os("RUNFILES_DIR").map(|d| PathBuf::from(d).join("MANIFEST")),
        srcdir.as_ref().map(|d| d.join("MANIFEST")),
        std::env::current_exe()
            .ok()
            .map(|exe| PathBuf::from(format!("{}.runfiles/MANIFEST", exe.display()))),
    ]
    .into_iter()
    .flatten()
    .find_map(|p| std::fs::read_to_string(p).ok())?;
    let resolve = |key: &str| srcdir.as_ref().map(|d| d.join(key));
    let (file_suffix, dir_infix) = (format!("/{suffix}"), format!("/{suffix}/"));
    manifest.lines().find_map(|line| {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        if key == suffix || key.ends_with(&file_suffix) {
            let target = (!value.is_empty()).then(|| PathBuf::from(value));
            return resolve(key).filter(|p| p.exists()).or(target);
        }
        let (dir_key, rest) = key.split_at(format!("/{key}").find(&dir_infix)? + suffix.len());
        resolve(dir_key)
            .filter(|d| d.is_dir())
            .or_else(|| value.strip_suffix(rest).filter(|v| !v.is_empty()).map(PathBuf::from))
    })
}

fn golden_routes() -> Vec<(String, PathBuf)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, PathBuf)>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().collect();
        entries.sort_by_key(|e| e.path());
        for e in entries {
            let p = e.path();
            if p.is_dir() {
                walk(&p, root, out);
            } else if p.extension().is_some_and(|x| x == "pb") {
                let name = p.strip_prefix(root).unwrap().display().to_string();
                out.push((name, p));
            }
        }
    }
    let root = runfile("compilers/jsx/testdata/golden");
    let mut out = Vec::new();
    walk(&root, &root, &mut out);
    out
}

/// The sheet mobile receives today for the reference app: framework layer plus the app's global
/// stylesheet, exactly as the bundler builds it.
fn app_sheet() -> StyleSheet {
    // The bundler only reads an absolute path when no app directory is given.
    let css = std::path::absolute(runfile("apps/aetherux/src/styles/global.css")).unwrap();
    build_global_style_bundle(
        &[css.display().to_string()],
        None,
        None,
        &AtomicStyleRegistry::default(),
        CompilerProfile::Parity,
    )
    .proto_stylesheet
}

/// Mobile ignores `css_passthrough` (web-only); compare everything else.
fn bytes(style: &LayoutStyle) -> Vec<u8> {
    let mut s = style.clone();
    s.css_passthrough_mut().clear();
    s.serialize().unwrap()
}

/// Today's effective style for `node` in the base state, hovered, and pressed.
fn legacy(resolver: &LegacyCascade, node: UINodeView<'_>) -> [LayoutStyle; 3] {
    let mut owned: UINode = node.to_owned();
    // `apply_classes_to_node` visits one node; children are linked separately.
    owned.children_mut().clear();
    resolver.apply_classes_to_node(owned.as_mut());
    let base =
        if owned.has_layout_style() { owned.layout_style().to_owned() } else { LayoutStyle::new() };
    let overlay = |has: bool, state: Option<LayoutStyle>| {
        let mut s = base.clone();
        if has {
            if let Some(state) = state {
                merge_layout_style(&mut s, state.as_view());
            }
        }
        s
    };
    let hover = overlay(
        owned.has_hover_style() && owned.hover_style().has_layout_style(),
        Some(owned.hover_style().layout_style().to_owned()),
    );
    let pressed = overlay(
        owned.has_active_style() && owned.active_style().has_layout_style(),
        Some(owned.active_style().layout_style().to_owned()),
    );
    [base.clone(), hover, pressed]
}

fn linked_states(node: &LinkedNode) -> [Vec<u8>; 3] {
    let r = &node.resolved;
    [
        bytes(r.with_states(&[])),
        bytes(r.with_states(&[InteractionState::Hover])),
        bytes(r.with_states(&[InteractionState::Pressed])),
    ]
}

fn visit<'a>(node: UINodeView<'a>, out: &mut Vec<UINodeView<'a>>) {
    out.push(node);
    for child in node.children() {
        visit(child, out);
    }
}

#[test]
fn linker_matches_todays_mobile_cascade_and_attributes_every_difference() {
    let base_sheet = app_sheet();
    let routes = golden_routes();
    assert!(routes.len() >= 18, "only {} route goldens found", routes.len());

    let mut legacy_mismatches: Vec<String> = Vec::new();
    let mut by_feature: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    let mut combined: Vec<String> = Vec::new();
    let (mut nodes_total, mut nodes_styled, mut nodes_differing) = (0usize, 0usize, 0usize);
    let mut dumps = String::new();

    for (name, path) in &routes {
        let raw = std::fs::read(path).unwrap();
        // The compiler output as authored: `UpbNodeTree::parse` drops unlinked inline styles.
        let screen =
            UpbNodeTree::parse_screen_envelope(&raw).unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut resolver = LegacyCascade::default();
        resolver.load_stylesheet(&base_sheet);
        let mut index = RuleIndex::new();
        index.add_sheet(base_sheet.as_view(), "app");
        if let Ok(response) = LayoutResponse::parse(strip_dev_marker(&raw)) {
            if response.has_style_table() {
                if let Ok(route_sheet) = StyleSheet::parse(response.style_table()) {
                    resolver.load_stylesheet(&route_sheet);
                    index.add_sheet(route_sheet.as_view(), "route");
                }
            }
        }

        let root = screen.root();
        let mut views = Vec::new();
        visit(root, &mut views);
        let legacy_linked = link_screen(root, &index, &LinkOptions::LEGACY);
        let css_linked = link_screen(root, &index, &LinkOptions::CSS);
        let features: Vec<(&str, Vec<LinkedNode>)> = LinkOptions::single_features()
            .into_iter()
            .map(|(f, o)| (f, link_screen(root, &index, &o)))
            .collect();
        assert_eq!(views.len(), legacy_linked.len());

        for (i, view) in views.iter().enumerate() {
            nodes_total += 1;
            let node = &legacy_linked[i];
            if !node.resolved.matched.is_empty() {
                nodes_styled += 1;
            }
            let today: Vec<Vec<u8>> = legacy(&resolver, *view).iter().map(bytes).collect();
            let label = format!("{name}#{}", node.intent.node_id);
            let ours = linked_states(node);
            for (s, state) in ["base", "hover", "pressed"].iter().enumerate() {
                if today[s] != ours[s] {
                    legacy_mismatches.push(format!(
                        "{label} [{state}] classes={:?}",
                        node.intent.static_classes
                    ));
                }
            }
            let legacy_full: Vec<Vec<u8>> = node.resolved.combos.iter().map(bytes).collect();
            let css = &css_linked[i];
            let css_full: Vec<Vec<u8>> = css.resolved.combos.iter().map(bytes).collect();
            if css_full == legacy_full && css.resolved.states == node.resolved.states {
                continue;
            }
            nodes_differing += 1;
            let causes: Vec<&str> = features
                .iter()
                .filter(|(_, linked)| {
                    let f = &linked[i].resolved;
                    f.states != node.resolved.states
                        || f.combos.iter().map(bytes).collect::<Vec<_>>() != legacy_full
                })
                .map(|(f, _)| *f)
                .collect();
            if causes.is_empty() {
                combined.push(label.clone());
            }
            for f in causes {
                by_feature.entry(f).or_default().push(label.clone());
            }
        }
        let _ = writeln!(dumps, "=== {name} ===\n{}", dump(&css_linked));
    }

    let mut report = String::new();
    let _ = writeln!(
        report,
        "STYLE LINKER EQUIVALENCE: {} routes, {nodes_total} nodes, {nodes_styled} with matched \
         rules, {nodes_differing} differ under CSS semantics",
        routes.len()
    );
    for (feature, nodes) in &by_feature {
        let _ = writeln!(report, "  {feature}: {} nodes", nodes.len());
        for n in nodes.iter().take(8) {
            let _ = writeln!(report, "    {n}");
        }
    }
    let _ = writeln!(report, "  only in combination: {} nodes", combined.len());
    for n in combined.iter().take(8) {
        let _ = writeln!(report, "    {n}");
    }
    eprintln!("{report}");
    if let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        let _ = std::fs::write(Path::new(&dir).join("styles_equivalence.txt"), &report);
        let _ = std::fs::write(Path::new(&dir).join("styles_dump.txt"), &dumps);
    }

    // Floor: the app stylesheet must load (its classes style hundreds of golden nodes).
    assert!(nodes_styled >= 200, "only {nodes_styled} nodes matched a rule; did the sheet load?");
    assert!(
        legacy_mismatches.is_empty(),
        "LinkOptions::LEGACY differs from apply_classes_to_node on {} node states:\n{}",
        legacy_mismatches.len(),
        legacy_mismatches.iter().take(40).cloned().collect::<Vec<_>>().join("\n")
    );
}

/// Step 2: every golden route linked into one app `StyleTable`. Each node's `style` id must
/// materialize back to exactly its resolved style, in every interaction combo, and interning must
/// actually share (far fewer sets than styled nodes).
#[test]
fn every_route_links_into_one_table_that_materializes_back() {
    let base_sheet = app_sheet();
    let mut table = TableBuilder::new();
    let mut expected: Vec<(String, u32, Vec<Vec<u8>>)> = Vec::new();
    let (mut nodes, mut switches) = (0usize, 0usize);
    let mut base_sets = std::collections::BTreeSet::new();
    let mut findings = Vec::new();
    for (name, path) in golden_routes() {
        let raw = std::fs::read(&path).unwrap();
        // The compiler output as authored: `UpbNodeTree::parse` drops unlinked inline styles.
        let mut screen =
            UpbNodeTree::parse_screen_envelope(&raw).unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut index = RuleIndex::new();
        index.add_sheet(base_sheet.as_view(), "app");
        let linked = link_screen(screen.root(), &index, &LinkOptions::CSS);
        findings.extend(link_tree(screen.root_mut(), &index, &LinkOptions::CSS, &mut table));
        let mut views = Vec::new();
        visit(screen.root(), &mut views);
        assert_eq!(views.len(), linked.len());
        for (view, l) in views.iter().zip(&linked) {
            nodes += 1;
            if view.has_style_switch() {
                switches += 1;
            }
            base_sets.insert(view.style());
            let combos: Vec<Vec<u8>> = l.resolved.combos.iter().map(bytes).collect();
            expected.push((format!("{name}#{}", l.intent.node_id), view.style(), combos));
        }
    }
    let sets_before_finish = table.set_count();
    let table = table.finish();
    let mut mismatches = Vec::new();
    for (label, id, combos) in &expected {
        for (i, want) in combos.iter().enumerate() {
            let got = materialize(&table, *id, i).map(|s| bytes(&s));
            if got.as_ref() != Some(want) {
                mismatches.push(format!("{label} combo {i}"));
            }
        }
    }
    let wire = table.serialize().unwrap().len();
    eprintln!(
        "STYLE TABLE: {nodes} nodes, {} sets, {} layout / {} text / {} paint facets, \
         {switches} switches, {wire} bytes, {} unenumerable class expressions",
        table.sets().len(),
        table.layouts().len(),
        table.texts().len(),
        table.paints().len(),
        findings.len()
    );
    assert_eq!(sets_before_finish, table.sets().len());
    assert!(
        mismatches.is_empty(),
        "{} mismatches:\n{}",
        mismatches.len(),
        mismatches[..mismatches.len().min(20)].join("\n")
    );
    // Switch cases (including one per enumerated override value) add sets of their own, so
    // sharing is measured on the sets nodes start in.
    assert!(
        base_sets.len() * 3 < nodes,
        "interning shares too little: {} sets for {nodes} nodes",
        base_sets.len()
    );
}

#[test]
fn core_and_linker_agree_on_style_switch_keys() {
    use aether_client_core_shared::token_resolver::style_switch_key as core_key;
    let flags =
        aether_styles::SemanticFlags { disabled: true, selected: true, ..Default::default() };
    for list in ["b .a a", "", "  x  "] {
        assert_eq!(
            aether_styles::link::style_switch_key([list], flags),
            core_key([list], true, false, true, false)
        );
    }
}

/// A serialized `PaintFacet` split into its surface (background, border colors, shadow, …) and
/// its ink (the paint part of `text_style`: text color and decoration).
fn surface_and_ink(bytes: &[u8]) -> (Vec<u8>, Vec<u8>) {
    fn varint(bytes: &[u8], i: &mut usize) -> u64 {
        let mut v = 0u64;
        let mut shift = 0;
        loop {
            let b = bytes[*i];
            *i += 1;
            v |= u64::from(b & 0x7f) << shift;
            if b < 0x80 {
                return v;
            }
            shift += 7;
        }
    }
    const TEXT_STYLE: u64 = 26;
    let (mut surface, mut ink) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        let tag = varint(bytes, &mut i);
        match tag & 7 {
            0 => {
                varint(bytes, &mut i);
            }
            1 => i += 8,
            2 => {
                let n = varint(bytes, &mut i) as usize;
                i += n;
            }
            5 => i += 4,
            _ => panic!("unexpected wire type in a paint facet"),
        }
        let record = &bytes[start..i];
        if tag >> 3 == TEXT_STYLE {
            ink.extend_from_slice(record);
        } else {
            surface.extend_from_slice(record);
        }
    }
    (surface, ink)
}

fn brotli_len(bytes: &[u8]) -> usize {
    let mut out = Vec::new();
    let params = brotli::enc::BrotliEncoderParams { quality: 11, ..Default::default() };
    brotli::BrotliCompress(&mut &bytes[..], &mut out, &params).unwrap();
    out.len()
}

/// Every style id of `screen`, in walk order (each node's `style`, its switch cases, its runs).
fn ordered_style_ids(screen: &mut layout_rust_proto::UIScreen) -> Vec<u32> {
    let mut ids = Vec::new();
    remap_style_ids(screen, &mut |id| {
        ids.push(id);
        id
    });
    ids
}

/// The style payload ledger (design doc §8.3): per golden route, the compiled screen, the linked
/// screen (what web SSR renders from), the screen a native client receives, and its route table
/// (inside both, as `UIScreen.route_styles`); then the app `StyleTable` the partition leaves
/// (§8.1) and, for comparison, the single table every route links into before it. Raw and
/// brotli-compressed (gzip output depends on the machine's zlib build, so it is not recorded).
/// Also checks that the partition is lossless: every id of every screen materializes, through
/// the app table plus that screen's route table, to the style it had in the single table.
/// Regenerate `testdata/payload_ledger.txt` with `AETHER_UPDATE_LEDGER=1` (written to the test's
/// undeclared outputs).
#[test]
fn payload_ledger_matches_golden() {
    let base_sheet = app_sheet();
    let mut index = RuleIndex::new();
    index.add_sheet(base_sheet.as_view(), "app");
    let mut table = TableBuilder::new();
    let mut screens = Vec::new();
    for (name, path) in golden_routes() {
        let raw = std::fs::read(&path).unwrap();
        // The compiler output as authored: `UpbNodeTree::parse` drops unlinked inline styles.
        let mut screen =
            UpbNodeTree::parse_screen_envelope(&raw).unwrap_or_else(|e| panic!("{name}: {e}"));
        let compiled = screen.serialize().unwrap().len();
        link_tree(screen.root_mut(), &index, &LinkOptions::CSS, &mut table);
        screens.push((name, compiled, screen));
    }
    let unpartitioned = table.finish();
    let before: Vec<Vec<u32>> = screens.iter_mut().map(|(_, _, s)| ordered_style_ids(s)).collect();
    let mut routes: Vec<PartitionRoute<'_>> =
        screens.iter_mut().map(|(_, _, screen)| PartitionRoute { screen, shared: false }).collect();
    let app = partition_routes(&unpartitioned, &mut routes, PartitionOptions::default());
    drop(routes);

    let mut lines = Vec::new();
    let (mut compiled_total, mut linked_total, mut native_total) = (0usize, 0usize, 0usize);
    let (mut linked_all, mut native_all, mut routes_all) = (Vec::new(), Vec::new(), Vec::new());
    let (mut route_tables, mut route_sets) = (0usize, 0usize);
    let mut lossy = Vec::new();
    for ((name, compiled, screen), old_ids) in screens.iter_mut().zip(&before) {
        let route = screen.route_styles().to_owned();
        let resolved_through =
            if screen.has_route_styles() { overlay(&app, &route).unwrap() } else { app.clone() };
        for (old, new) in old_ids.iter().zip(ordered_style_ids(screen)) {
            let combos = unpartitioned.sets().get(*old as usize - 1).unwrap().combos().len();
            for combo in 0..combos {
                let want = materialize(&unpartitioned, *old, combo).map(|s| bytes(&s));
                if materialize(&resolved_through, new, combo).map(|s| bytes(&s)) != want {
                    lossy.push(format!("{name}: set {old} -> {new} combo {combo}"));
                }
            }
        }
        let route_bytes = if screen.has_route_styles() {
            route_tables += 1;
            route_sets += route.sets().len();
            route.serialize().unwrap().to_vec()
        } else {
            Vec::new()
        };
        screen.set_style_table_hash("ledger");
        let linked = aether_wire::Canonical::serialize_canonical(&*screen).unwrap();
        // Canonical bytes: map entry order would otherwise vary between runs.
        let native = <layout_rust_proto::UIScreen as aether_wire::Canonical>::canonicalize_bytes(
            &aether_styles::native_screen_bytes(screen),
        )
        .unwrap();
        compiled_total += *compiled;
        linked_total += linked.len();
        native_total += native.len();
        lines.push(format!(
            "{name}  compiled={compiled}  linked={}  linked_brotli={}  native={}  native_brotli={}  \
             route_table={}",
            linked.len(),
            brotli_len(&linked),
            native.len(),
            brotli_len(&native),
            route_bytes.len()
        ));
        linked_all.extend_from_slice(&linked);
        native_all.extend_from_slice(&native);
        routes_all.extend_from_slice(&route_bytes);
    }
    assert!(
        lossy.is_empty(),
        "{} lossy ids:\n{}",
        lossy.len(),
        lossy[..lossy.len().min(20)].join("\n")
    );
    let mut ledger = String::from(
        "# Style payload ledger (design doc §8.3). Regenerate with AETHER_UPDATE_LEDGER=1\n\
         # (compilers/styles/tests/equivalence_test.rs).\n",
    );
    for l in &lines {
        ledger.push_str(l);
        ledger.push('\n');
    }
    let _ = writeln!(
        ledger,
        "TOTAL screens  compiled={compiled_total}  linked={linked_total}  linked_brotli={}  \
         native={native_total}  native_brotli={}",
        brotli_len(&linked_all),
        brotli_len(&native_all)
    );
    let table_line = |label: &str, t: &layout_rust_proto::StyleTable| {
        let b = t.serialize().unwrap();
        format!(
            "TOTAL {label}  bytes={}  brotli={}  sets={}  layout={}  text={}  paint={}",
            b.len(),
            brotli_len(&b),
            t.sets().len(),
            t.layouts().len(),
            t.texts().len(),
            t.paints().len()
        )
    };
    let _ = writeln!(ledger, "{}", table_line("app_table", &app));
    let _ = writeln!(
        ledger,
        "TOTAL route_tables  routes={route_tables}  bytes={}  brotli={}  sets={route_sets}",
        routes_all.len(),
        brotli_len(&routes_all)
    );
    let _ = writeln!(ledger, "{}", table_line("unpartitioned_table", &unpartitioned));
    // Design doc §14 Q1: what splitting `PaintFacet` into surface and ink would intern.
    let (mut surfaces, mut inks) = (BTreeSet::new(), BTreeSet::new());
    let mut paint_bytes = 0;
    for p in unpartitioned.paints() {
        let b = p.serialize().unwrap();
        paint_bytes += b.len();
        let (surface, ink) = surface_and_ink(&b);
        surfaces.insert(surface);
        inks.insert(ink);
    }
    let _ = writeln!(
        ledger,
        "TOTAL paint_split  paints={}  paint_bytes={paint_bytes}  surfaces={}  inks={}  \
         split_bytes={}",
        unpartitioned.paints().len(),
        surfaces.len(),
        inks.len(),
        surfaces.iter().chain(&inks).map(Vec::len).sum::<usize>()
    );
    eprintln!("{ledger}");
    if std::env::var("AETHER_UPDATE_LEDGER").is_ok() {
        if let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
            std::fs::write(Path::new(&dir).join("payload_ledger.txt"), &ledger).unwrap();
        }
        return;
    }
    let golden = std::fs::read_to_string(runfile("compilers/styles/testdata/payload_ledger.txt"))
        .unwrap_or_default();
    assert_eq!(golden, ledger, "payload ledger changed; regenerate with AETHER_UPDATE_LEDGER=1");
}

#[test]
fn app_and_template_stylesheets_contain_no_internal_ae_selectors() {
    for rel in ["apps/aetherux/src/styles/global.css", "apps/templates/blank/src/styles/global.css"]
    {
        let css = std::fs::read_to_string(runfile(rel)).unwrap();
        assert!(
            !css.contains(".ae-"),
            "{rel} must not reference internal `.ae-*` framework classes"
        );
    }

    let blank_tokens =
        std::fs::read_to_string(runfile("apps/templates/blank/src/styles/tokens.json")).unwrap();
    assert!(
        !blank_tokens.contains("\"\":"),
        "apps/templates/blank/src/styles/tokens.json must not contain empty-string keys"
    );
}

/// A chip's selected state (`a11y_selected` on a plain chip, `is_selected` on a pressable one,
/// as the compilers emit it) selects `.ae-chip:selected` in the reference app's stylesheet: a
/// static one links to a different style than the unselected chip, and a bound one
/// (`aria-selected` / `selected` bindings) gets a style switch with a case per state.
#[test]
fn chip_selected_links_to_the_selected_style() {
    use layout_rust_proto::{NodeType, StateBinding};
    let sheet = app_sheet();
    let mut index = RuleIndex::new();
    index.add_sheet(sheet.as_view(), "app");
    let chip = |id: &str, ty: NodeType| {
        let mut n = UINode::new();
        n.set_id(id);
        n.set_type(ty);
        n.class_selectors_mut().push("ae-chip");
        n
    };
    // The linker reads a bound flag off the binding's key; the expression is the core's.
    let bind = |n: &mut UINode, key: &str| {
        let mut b = StateBinding::new();
        b.set_key(key);
        n.state_bindings_mut().push(b);
    };
    let plain = chip("plain", NodeType::Text);
    let mut plain_on = chip("plain_on", NodeType::Text);
    plain_on.set_a11y_selected(true);
    let mut toggle_on = chip("toggle_on", NodeType::Button);
    toggle_on.set_is_selected(true);
    toggle_on.set_a11y_pressed(true);
    let mut plain_bound = chip("plain_bound", NodeType::Text);
    bind(&mut plain_bound, "aria-selected");
    let mut toggle_bound = chip("toggle_bound", NodeType::Button);
    bind(&mut toggle_bound, "selected");
    bind(&mut toggle_bound, "aria-pressed");
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);
    for n in [plain, plain_on, toggle_on, plain_bound, toggle_bound] {
        root.children_mut().push(n);
    }
    let mut table = TableBuilder::new();
    link_tree(root.as_mut(), &index, &LinkOptions::CSS, &mut table);
    let child = |i: usize| root.children().get(i).unwrap();
    assert_ne!(child(0).style(), child(1).style(), "a selected chip has the :selected style");
    assert_ne!(child(0).style(), child(2).style(), "a pressed chip has the :selected style");
    for i in [3, 4] {
        let n = child(i);
        assert!(n.has_style_switch(), "{}: no style switch", n.id());
        let keys: Vec<String> =
            n.style_switch().cases().iter().map(|c| c.key().to_string()).collect();
        assert!(keys.iter().any(|k| k.ends_with("|selected")), "{}: {keys:?}", n.id());
        assert!(keys.iter().any(|k| k.ends_with('|')), "{}: {keys:?}", n.id());
    }
}

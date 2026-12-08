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

//! Web atomic emitter parity (Aether v2 step 3): the browser's own cascade is the oracle.
//!
//! Every golden route is rendered twice and loaded into headless Chrome:
//!
//!   * **atomic**: what ships. Web SSR resolves each node's app classes with the style linker and
//!     renders them as atomic classes; the app layer holds only the residual (tag, `:root`,
//!     keyframe) rules.
//!   * **native**: the reference. The same SSR with no app rules loaded, so every authored class
//!     stays on its element and only inline styles become atomic classes, under the app's full
//!     class rules in `@layer app`: the cascade the browser computes itself.
//!
//! `getComputedStyle` of every `[id]` element must agree on the properties below. A difference
//! is a defect in the linker's cascade or in the projection of a resolved style to CSS, except
//! for the documented mobile-semantics choices in [`known_difference`].

use aether_web_ssr::layout_rust_proto::{Layer, StyleSheet};
use aether_web_ssr::CompilerProfile;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

const CORE_TOKENS_JSON: &str = include_str!("../core/styles/tokens.json");
const APP_TOKENS_JSON: &str = include_str!("../apps/aetherux/src/styles/tokens.json");
const APP_THEME_CSS: &str = include_str!("../apps/aetherux/src/styles/global.css");
const APP_THEME_LAYER_CSS: &str = include_str!("../apps/aetherux/src/styles/theme.css");
const APP_THEME_WEB_CSS: &str = include_str!("../apps/aetherux/src/styles/theme.web.css");

const GOLDEN_ROUTE_SUFFIXES: &[&str] = &[
    "compilers/jsx/testdata/golden/aetherux/jsx/00_overview_hub.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/01_layout_fundamentals.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/02_interactive_states.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/03_design_tokens_theming.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/04_navigation_routing.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/05_scroll_repeating_feeds.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/06_gestures_animations.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/07_vector_canvas.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/08_rich_third_party_views.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/09_todomvc.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/10_device_integrations.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/11_inpage_navigation.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/12_streaming_ssr.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/13_component_gallery.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/14_offline.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/15_async_resources.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/16_entities.pb",
];

/// The computed properties compared. Longhands only: `getComputedStyle` serializes shorthands
/// inconsistently.
const PROPERTIES: &[&str] = &[
    "display",
    "position",
    "box-sizing",
    "flex-direction",
    "flex-wrap",
    "flex-grow",
    "flex-shrink",
    "flex-basis",
    "justify-content",
    "align-items",
    "align-self",
    "justify-items",
    "justify-self",
    "width",
    "height",
    "min-width",
    "min-height",
    "max-width",
    "max-height",
    "aspect-ratio",
    "padding-top",
    "padding-right",
    "padding-bottom",
    "padding-left",
    "margin-top",
    "margin-right",
    "margin-bottom",
    "margin-left",
    "row-gap",
    "column-gap",
    "top",
    "right",
    "bottom",
    "left",
    "z-index",
    "overflow-x",
    "overflow-y",
    "opacity",
    "cursor",
    "background-color",
    "background-image",
    "background-size",
    "border-top-width",
    "border-right-width",
    "border-bottom-width",
    "border-left-width",
    "border-top-style",
    "border-right-style",
    "border-bottom-style",
    "border-left-style",
    "border-top-color",
    "border-right-color",
    "border-bottom-color",
    "border-left-color",
    "border-top-left-radius",
    "border-top-right-radius",
    "border-bottom-right-radius",
    "border-bottom-left-radius",
    "box-shadow",
    "outline-style",
    "outline-width",
    "outline-color",
    "transform",
    "transform-origin",
    "color",
    "font-family",
    "font-size",
    "font-weight",
    "font-style",
    "line-height",
    "letter-spacing",
    "text-align",
    "text-transform",
    "text-decoration-line",
    "text-overflow",
    "white-space",
    "word-break",
    "vertical-align",
    "list-style-type",
    "border-collapse",
    "accent-color",
];

fn find_runfile(suffix: &str) -> PathBuf {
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
        .find(|c| c.is_file())
        .cloned()
        .or_else(|| runfile_by_suffix(suffix).filter(|p| p.is_file()))
        .unwrap_or_else(|| {
            panic!("no runfile for `{suffix}`; tried {candidates:?} and the manifest")
        })
}

/// The runfile for the project-relative `suffix`, wherever the project sits in the workspace:
/// under the project's runfiles directory, else the runfiles manifest entry whose path is `suffix`
/// or ends in `/{suffix}` (in the runfiles tree when that exists, else the entry's target). A
/// directory `suffix` resolves through any manifest entry under it.
fn runfile_by_suffix(suffix: &str) -> Option<PathBuf> {
    let srcdir = std::env::var_os("TEST_SRCDIR").map(PathBuf::from);
    // `file!()` is this source's path from the workspace root; less its project-relative path, it
    // locates the project in the runfiles tree.
    let project = file!().strip_suffix("conformance/web_atomic_parity_test.rs").unwrap_or_default();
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

fn deep_merge_json(base: &mut serde_json::Value, over: &serde_json::Value) {
    match (base, over) {
        (serde_json::Value::Object(b), serde_json::Value::Object(o)) => {
            for (k, v) in o {
                deep_merge_json(b.entry(k.clone()).or_insert(serde_json::Value::Null), v);
            }
        }
        (b, o) => *b = o.clone(),
    }
}

fn collect_token_vars(val: &serde_json::Value, path: &mut Vec<String>, out: &mut String) {
    let Some(obj) = val.as_object() else { return };
    if let Some(v) = obj.get("$value").or_else(|| obj.get("value")) {
        let value = match v {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Number(n) => format!("{n}px"),
            other => other.to_string(),
        };
        out.push_str(&format!("  --{}: {};\n", path.join("-"), value));
        return;
    }
    for (k, sub) in obj {
        path.push(k.clone());
        collect_token_vars(sub, path, out);
        path.pop();
    }
}

fn tokens_css() -> String {
    let mut merged: serde_json::Value = serde_json::from_str(CORE_TOKENS_JSON).unwrap();
    deep_merge_json(&mut merged, &serde_json::from_str(APP_TOKENS_JSON).unwrap());
    let mut css = String::from(":root {\n");
    collect_token_vars(&merged, &mut Vec::new(), &mut css);
    css.push('}');
    css
}

/// The app's rules as the bundle carries them: the `StyleSheet` (components, theme and app
/// layers) and
/// the app layer's CSS with and without its class rules.
struct AppStyles {
    sheet: StyleSheet,
    full_app_css: String,
    residual_app_css: String,
}

fn app_styles() -> AppStyles {
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let framework = format!(
        "{}\n{}",
        aether_web_ssr::get_aether_base_css(),
        aether_web_ssr::get_aether_components_css()
    );
    let (comp_layer, _, _) = aether_web_ssr::css::parse_css_to_layer_with_sink(
        Layer::Components,
        "components",
        &framework,
        CompilerProfile::Permissive,
        "components.css",
        &mut sink,
    );
    let (theme_layer, _, _) = aether_web_ssr::css::parse_css_to_layer_with_sink(
        Layer::Theme,
        "theme",
        APP_THEME_LAYER_CSS,
        CompilerProfile::Permissive,
        "theme.css",
        &mut sink,
    );
    let (app_layer, app_css, _) = aether_web_ssr::css::parse_css_to_layer_with_sink(
        Layer::App,
        "app",
        APP_THEME_CSS,
        CompilerProfile::Permissive,
        "global.css",
        &mut sink,
    );
    let mut sheet = StyleSheet::new();
    sheet.layers_mut().push(comp_layer);
    sheet.layers_mut().push(theme_layer);
    sheet.layers_mut().push(app_layer);
    AppStyles {
        sheet,
        residual_app_css: aether_web_ssr::css::strip_class_rules(&app_css),
        full_app_css: app_css,
    }
}

fn render(
    pb: &[u8],
    registry: &aether_web_ssr::css::FrozenAtomicRegistry,
    app_css: &str,
) -> String {
    let artifacts = aether_web_ssr::transcode_protobuf_direct_single_pass(
        pb,
        "/parity",
        "/_aether/styles/aether.css",
        "parity",
        "{}",
        true,
        registry,
    )
    .expect("web SSR");
    let mut body = artifacts.shell_root_html.clone();
    for frag in &artifacts.deferred_fragments {
        body.push_str(&frag.html_content);
    }
    format!(
        r#"<!DOCTYPE html><html><head><meta charset="utf-8"><style>
{order}
@layer reset {{ {reset} }}
@layer tokens {{ {tokens} }}
@layer components {{ {base}
{comp}
{web_base}
{web_comp}
{docs}
{web_docs} }}
@layer theme {{ {theme}
{theme_web}
{docs_theme}
{web_docs_theme} }}
@layer app {{ {app_css} }}
</style><style>{inlined}</style>
<style>html, body {{ margin: 0; width: 360px; }}
*, *::before, *::after {{ animation: none !important; transition: none !important; }}</style></head>
<body><div id="ae-root">{body}</div></body></html>"#,
        order = aether_web_ssr::atomic::LAYER_ORDER,
        theme = APP_THEME_LAYER_CSS,
        theme_web = APP_THEME_WEB_CSS,
        reset = aether_web_ssr::get_core_reset_css(),
        tokens = tokens_css(),
        base = aether_web_ssr::get_aether_base_css(),
        comp = aether_web_ssr::get_aether_components_css(),
        docs = aether_web_ssr::get_aether_docs_css(),
        web_base = aether_web_ssr::get_aether_base_web_css(),
        web_comp = aether_web_ssr::get_aether_components_web_css(),
        web_docs = aether_web_ssr::get_aether_docs_web_css(),
        docs_theme = aether_web_ssr::get_aether_docs_theme_css(),
        web_docs_theme = aether_web_ssr::get_aether_docs_theme_web_css(),
        inlined = artifacts.inlined_css,
    )
}

fn escape_srcdoc(html: &str) -> String {
    html.replace('&', "&amp;").replace('"', "&quot;")
}

type Computed = BTreeMap<String, BTreeMap<String, BTreeMap<String, String>>>;

/// `getComputedStyle` of every `[id]` element of every page, by page key then id.
fn computed_styles(pages: &[(String, String)]) -> Computed {
    let mut frames = String::new();
    for (key, html) in pages {
        frames.push_str(&format!(
            r#"<iframe data-key="{key}" width="360" height="640" srcdoc="{}"></iframe>"#,
            escape_srcdoc(html)
        ));
    }
    let props = serde_json::to_string(PROPERTIES).unwrap();
    let harness = format!(
        r#"<!DOCTYPE html><html><body>{frames}<pre id="out"></pre><script>
window.addEventListener('load', () => {{
  const props = {props};
  const all = {{}};
  for (const f of document.querySelectorAll('iframe[data-key]')) {{
    const map = {{}};
    let idx = 0;
    for (const el of f.contentDocument.querySelectorAll('#ae-root *')) {{
      idx += 1;
      const id = el.getAttribute('id') || `${{el.tagName.toLowerCase()}}@${{idx}}`;
      const cs = f.contentWindow.getComputedStyle(el);
      const o = {{}};
      for (const p of props) o[p] = cs.getPropertyValue(p);
      map[id] = o;
    }}
    all[f.getAttribute('data-key')] = map;
  }}
  document.getElementById('out').textContent = '__START__' + JSON.stringify(all) + '__END__';
}});
</script></body></html>"#
    );
    let tmp = std::env::temp_dir();
    let html_path = tmp.join(format!("aether_atomic_parity_{}.html", std::process::id()));
    let profile = tmp.join(format!("aether_atomic_parity_profile_{}", std::process::id()));
    std::fs::create_dir_all(&profile).unwrap();
    std::fs::write(&html_path, &harness).unwrap();
    let output = Command::new("/usr/bin/google-chrome")
        .args(["--headless", "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage"])
        .arg("--hide-scrollbars")
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg("--window-size=360,640")
        .arg("--dump-dom")
        .arg(format!("file://{}", html_path.display()))
        .output()
        .expect("run /usr/bin/google-chrome");
    let _ = std::fs::remove_file(&html_path);
    let _ = std::fs::remove_dir_all(&profile);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let start = stdout.find("__START__").unwrap_or_else(|| {
        panic!("no output from Chrome: {}", String::from_utf8_lossy(&output.stderr))
    }) + "__START__".len();
    let end = stdout[start..].find("__END__").unwrap() + start;
    let json = stdout[start..end]
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    serde_json::from_str(&json).expect("computed style JSON")
}

/// Deliberate differences from the browser's cascade, which follow native semantics.
fn known_difference(prop: &str, native: &str, atomic: &str, atomic_align_self: &str) -> bool {
    // A growing flex item may shrink below its content on Android and iOS, so the resolved
    // style carries `min-width/min-height: 0` with any `flex-grow` (README §flex).
    ((prop == "min-width" || prop == "min-height") && native == "auto" && atomic == "0px")
        // `align-self: center` renders as `.ae-self-center`, which also sets `justify-self:
        // center` when it is unset, as the native cascade does (core/src/computed.rs Rule 7,
        // core/layout_solver/README.md); the browser's cascade of an authored class sets only
        // `align-self`.
        || (prop == "justify-self"
            && native == "auto"
            && atomic == "center"
            && atomic_align_self == "center")
}

#[test]
fn atomic_classes_compute_like_the_native_cascade() {
    let styles = app_styles();
    let native_registry = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();
    let atomic_registry = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze()
    .with_web_styles(styles.sheet.as_view());

    let mut pages = Vec::new();
    for suffix in GOLDEN_ROUTE_SUFFIXES {
        let pb = std::fs::read(find_runfile(suffix)).expect("read golden route");
        let name = Path::new(suffix).file_stem().unwrap().to_string_lossy().to_string();
        pages.push((format!("{name}/native"), render(&pb, &native_registry, &styles.full_app_css)));
        pages.push((
            format!("{name}/atomic"),
            render(&pb, &atomic_registry, &styles.residual_app_css),
        ));
    }
    let computed = computed_styles(&pages);

    let mut diffs: Vec<String> = Vec::new();
    let mut compared = 0usize;
    for suffix in GOLDEN_ROUTE_SUFFIXES {
        let name = Path::new(suffix).file_stem().unwrap().to_string_lossy().to_string();
        let native = &computed[&format!("{name}/native")];
        let atomic = &computed[&format!("{name}/atomic")];
        assert_eq!(
            native.keys().collect::<Vec<_>>(),
            atomic.keys().collect::<Vec<_>>(),
            "{name}: the two renders have different elements"
        );
        for (id, n_props) in native {
            let a_props = &atomic[id];
            compared += 1;
            for prop in PROPERTIES {
                let (n, a) = (&n_props[*prop], &a_props[*prop]);
                if n != a && !known_difference(prop, n, a, &a_props["align-self"]) {
                    diffs.push(format!("{name} #{id} {prop}: native `{n}`, atomic `{a}`"));
                }
            }
        }
    }
    assert!(compared > 100, "only {compared} elements compared");
    assert!(
        diffs.is_empty(),
        "{} computed-style differences over {compared} elements:\n{}",
        diffs.len(),
        diffs.join("\n")
    );
}

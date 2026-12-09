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

//! Code on a right-to-left documentation page reads left to right.
//!
//! An Arabic page is compiled from Markdown, rendered by the web SSR under the framework's
//! style sheets, and laid out by headless Chrome (`/usr/bin/google-chrome`). For every inline
//! code element, and for the code inside each table-of-contents link, the characters must sit
//! on screen in their logical order. Without isolation the bidi algorithm reorders the
//! punctuation of the code against the surrounding Arabic: `<Router initialPath="/home">` drew
//! as `">Router initialPath="/home"<`, and `src/` as `/src`.
//!
//! The same document rendered left to right is the control: its code elements keep the
//! browser's default `unicode-bidi: normal`, so left-to-right pages are untouched.

use aether_common::DiagnosticSink;
use aether_md_compiler::compiler::{build_markdown_screen, ScreenBuildOptions};
use protobuf::Serialize;
use std::process::Command;

const CORE_TOKENS_JSON: &str = include_str!("../core/styles/tokens.json");

/// The document both pages render. Code with brackets, quotes, slashes and comparison
/// operators: the neutral characters the bidi algorithm reorders. One code span ends a source
/// line, so the soft break follows it.
const DOC_BODY: &str = r#"# التنقل والمسارات

يمكن للشاشة أن تحتفظ بمكدّس عروض خاص بها: `<Router initialPath="/home">`
مع عناصر فرعية `<Route path="/details">` في JSX.

انتقل باستخدام `<Link href="/products/42">` أو `router.push('/details')`،
وتتبع المسارات مجلد `src/` وملفات `.kt` و`.tsx`، واضغط <kbd>Ctrl+K</kbd> للبحث.

| الملف | القيمة |
| --- | --- |
| `total_errors > 0` | `"scripting": "disabled"` |

## الإصدارات الخفيفة (`"scripting": "disabled"`)

نص.

### المكوّن `<McpApp>`

نص.

```tsx
<Router initialPath="/home" />
```
"#;

/// The code spans of the document's headings, which the table of contents shows as plain text.
const TOC_CODE: &[&str] = &["\"scripting\": \"disabled\"", "<McpApp>"];

fn compile(lang: &str, dir: &str) -> Vec<u8> {
    let md = format!("---\nlang: {lang}\ndir: {dir}\n---\n{DOC_BODY}");
    let mut sink = DiagnosticSink::new();
    let (screen, _) = build_markdown_screen(
        &md,
        ScreenBuildOptions {
            current_file: Some("navigation.md"),
            current_route: Some("/docs/navigation"),
            sidebar: None,
            docs_manifest: None,
            app_name: "Aether",
            markdown_mounts: &[],
            chrome: None,
        },
        &mut sink,
    );
    screen.serialize().expect("serialize the compiled screen").to_vec()
}

fn collect_token_vars(val: &serde_json::Value, path: &mut Vec<String>, out: &mut String) {
    match val {
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                path.push(k.clone());
                collect_token_vars(v, path, out);
                path.pop();
            }
        }
        serde_json::Value::String(s) => out.push_str(&format!("--{}: {s};\n", path.join("-"))),
        serde_json::Value::Number(n) => out.push_str(&format!("--{}: {n};\n", path.join("-"))),
        _ => {}
    }
}

/// The page as a static build ships it: the framework's style sheets in their layers, the
/// document's atomic classes, and the locale's `lang` and `dir` on `<html>`.
fn render(pb: &[u8], lang: &str, dir: &str) -> String {
    let registry = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();
    let artifacts = aether_web_ssr::transcode_protobuf_direct_single_pass(
        pb,
        "/docs/navigation",
        "/_aether/styles/aether.css",
        "docs",
        "{}",
        true,
        &registry,
    )
    .expect("web SSR");
    let mut body = artifacts.shell_root_html.clone();
    for frag in &artifacts.deferred_fragments {
        body.push_str(&frag.html_content);
    }
    let mut tokens = String::from(":root {\n");
    collect_token_vars(
        &serde_json::from_str(CORE_TOKENS_JSON).unwrap(),
        &mut Vec::new(),
        &mut tokens,
    );
    tokens.push('}');
    format!(
        r#"<!DOCTYPE html><html lang="{lang}" dir="{dir}"><head><meta charset="utf-8"><style>
{order}
@layer reset {{ {reset} }}
@layer tokens {{ {tokens} }}
@layer components {{ {base}
{comp}
{web_base}
{web_comp}
{docs}
{web_docs} }}
@layer theme {{ {docs_theme}
{web_docs_theme} }}
</style><style>{inlined}</style>
<style>html, body {{ margin: 0; }}
*, *::before, *::after {{ animation: none !important; transition: none !important; }}</style></head>
<body><div id="ae-root">{body}</div></body></html>"#,
        order = aether_web_ssr::atomic::LAYER_ORDER,
        reset = aether_web_ssr::get_core_reset_css(),
        base = aether_web_ssr::get_aether_base_css(),
        comp = aether_web_ssr::get_aether_components_css(),
        web_base = aether_web_ssr::get_aether_base_web_css(),
        web_comp = aether_web_ssr::get_aether_components_web_css(),
        docs = aether_web_ssr::get_aether_docs_css(),
        web_docs = aether_web_ssr::get_aether_docs_web_css(),
        docs_theme = aether_web_ssr::get_aether_docs_theme_css(),
        web_docs_theme = aether_web_ssr::get_aether_docs_theme_web_css(),
        inlined = artifacts.inlined_css,
    )
}

/// Per page: every code element's logical text, its text in on-screen order, and its computed
/// `direction` and `unicode-bidi`; and the same for the code inside each table-of-contents link.
fn measure(pages: &[(&str, String)]) -> serde_json::Value {
    let mut frames = String::new();
    for (key, html) in pages {
        frames.push_str(&format!(
            r#"<iframe data-key="{key}" width="1280" height="2400" srcdoc="{}"></iframe>"#,
            html.replace('&', "&amp;").replace('"', "&quot;")
        ));
    }
    let toc_code = serde_json::to_string(TOC_CODE).unwrap();
    let harness = format!(
        r#"<!DOCTYPE html><html><body>{frames}<pre id="out"></pre><script>
// The characters of `node[start..end]` (whitespace and isolate controls skipped), in logical
// order and in on-screen order (by line, then left to right).
function orders(doc, pieces) {{
  const chars = [];
  for (const [node, start, end] of pieces) {{
    for (let i = start; i < end; i++) {{
      const c = node.data[i];
      if (/\s|[\u2066-\u2069]/.test(c)) continue;
      const r = doc.createRange(); r.setStart(node, i); r.setEnd(node, i + 1);
      const b = r.getBoundingClientRect();
      if (b.width === 0 && b.height === 0) continue;
      chars.push({{c, x: b.left, line: Math.round(b.top / 6)}});
    }}
  }}
  return {{
    logical: chars.map((c) => c.c).join(''),
    visual: [...chars].sort((a, b) => a.line - b.line || a.x - b.x).map((c) => c.c).join(''),
  }};
}}
function textPieces(doc, el) {{
  const w = doc.createTreeWalker(el, NodeFilter.SHOW_TEXT);
  const out = []; let n;
  while ((n = w.nextNode())) out.push([n, 0, n.data.length]);
  return out;
}}
window.addEventListener('load', () => {{
  const all = {{}};
  for (const f of document.querySelectorAll('iframe[data-key]')) {{
    const doc = f.contentDocument, win = f.contentWindow;
    const code = [];
    for (const el of doc.querySelectorAll('code, kbd')) {{
      if (el.closest('pre') || !el.getBoundingClientRect().width) continue;
      const cs = win.getComputedStyle(el);
      code.push({{...orders(doc, textPieces(doc, el)), direction: cs.direction, unicodeBidi: cs.unicodeBidi, tag: el.tagName.toLowerCase()}});
    }}
    const toc = [];
    for (const el of doc.querySelectorAll('.ae-doc-toc-link')) {{
      if (!el.getBoundingClientRect().width) continue;
      const t = el.firstChild;
      if (!t || t.nodeType !== 3) continue;
      for (const code of {toc_code}) {{
        const at = t.data.indexOf(code);
        if (at >= 0) toc.push({{code, ...orders(doc, [[t, at, at + code.length]])}});
      }}
    }}
    const pre = doc.querySelector('pre');
    all[f.getAttribute('data-key')] = {{
      dir: doc.documentElement.dir,
      code, toc,
      pre: pre ? win.getComputedStyle(pre).direction : null,
    }};
  }}
  document.getElementById('out').textContent = '__START__' + JSON.stringify(all) + '__END__';
}});
</script></body></html>"#
    );
    let tmp = std::env::temp_dir();
    let html_path = tmp.join(format!("aether_docs_rtl_code_{}.html", std::process::id()));
    let profile = tmp.join(format!("aether_docs_rtl_code_profile_{}", std::process::id()));
    std::fs::create_dir_all(&profile).unwrap();
    std::fs::write(&html_path, &harness).unwrap();
    let output = Command::new("/usr/bin/google-chrome")
        .args(["--headless", "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage"])
        .arg("--hide-scrollbars")
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg("--window-size=1280,900")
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
    serde_json::from_str(&json).expect("measurement JSON")
}

#[test]
fn code_on_right_to_left_docs_pages_reads_left_to_right() {
    let rtl = render(&compile("ar", "rtl"), "ar", "rtl");
    let ltr = render(&compile("en", "ltr"), "en", "ltr");
    let measured = measure(&[("rtl", rtl), ("ltr", ltr)]);
    let mut failures = Vec::new();

    for key in ["rtl", "ltr"] {
        let page = &measured[key];
        assert_eq!(page["dir"], key, "{key}: the page direction");
        let code = page["code"].as_array().unwrap();
        assert!(code.len() >= 10, "{key}: only {} code elements rendered", code.len());
        for c in code {
            if c["logical"] != c["visual"] {
                failures.push(format!(
                    "{key}: <{}> `{}` draws as `{}`",
                    c["tag"].as_str().unwrap(),
                    c["logical"].as_str().unwrap(),
                    c["visual"].as_str().unwrap()
                ));
            }
            if key == "rtl" && (c["direction"] != "ltr" || c["unicodeBidi"] != "isolate") {
                failures.push(format!(
                    "rtl: <{}> `{}` has direction {} and unicode-bidi {}, not ltr and isolate",
                    c["tag"].as_str().unwrap(),
                    c["logical"].as_str().unwrap(),
                    c["direction"],
                    c["unicodeBidi"]
                ));
            }
            if key == "ltr" && c["unicodeBidi"] != "normal" {
                failures.push(format!(
                    "ltr: <{}> `{}` changed to unicode-bidi {}",
                    c["tag"].as_str().unwrap(),
                    c["logical"].as_str().unwrap(),
                    c["unicodeBidi"]
                ));
            }
        }
        assert_eq!(page["pre"], "ltr", "{key}: code blocks are left to right");
    }

    // The table of contents shows each heading as plain text, code and all.
    for key in ["rtl", "ltr"] {
        let toc = measured[key]["toc"].as_array().unwrap();
        assert_eq!(toc.len(), TOC_CODE.len(), "{key}: table of contents code spans: {toc:?}");
        for t in toc {
            if t["logical"] != t["visual"] {
                failures.push(format!(
                    "{key}: the table of contents draws `{}` as `{}`",
                    t["code"].as_str().unwrap(),
                    t["visual"].as_str().unwrap()
                ));
            }
        }
    }

    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures.join("\n"));
}

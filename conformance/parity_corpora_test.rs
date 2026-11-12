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

//! Generates and checks the two shared mobile parity corpora:
//!
//! - `testdata/visual_style_zoo_corpus.json`: the text-free Visual Style Zoo. Every case is a
//!   `360x640` screen holding a vertical `ScrollView` whose sole wrapper `VStack` holds eight rows
//!   of fixed-size swatches (the shape both clients' lazy planners hoist into eight lazy items, so
//!   the flat canvas list path engages when `flatCanvasLists` is on) exercising one family of
//!   visual styles: backgrounds and gradients, borders and outlines, corner radii and clipping
//!   (logical properties under LTR and RTL), box shadows, transforms and opacity, and SVG
//!   primitives. Android (`RenderParityTest.kt`) and iOS (`RenderParityTest.swift`) rasterise each
//!   case and compare it against the same RGBA fingerprint golden (`visual_style_zoo_rgba.json`).
//! - `testdata/a11y_conformance_corpus.json`: screens plus the normalized accessibility nodes
//!   (`{nodeId, role, label, value, heading, states, customActions}`) both platforms must expose
//!   for the nodes carrying a `data-testid`, in the standard tree and in flat-canvas mode
//!   (`A11yConformanceTest.kt`, `A11yConformanceTest.swift`).
//!
//! The screens are authored below as TSX and compiled with the JSX compiler, so they lower
//! exactly as an app's screens do. The checked-in JSON must equal what this test generates.
//! Regenerate after editing a case:
//!
//! ```
//! bazel test //conformance:parity_corpora_test \
//!   --test_env=AETHER_UPDATE_PARITY_CORPORA=1
//! ```
//!
//! which writes both files to the test's undeclared outputs (`outputs.zip`), or run the test
//! binary with `AETHER_PARITY_CORPORA_OUT_DIR=<dir>` to write them to `<dir>`.

use layout_rust_proto::{NodeType, UINodeView, UIScreen};
use protobuf::Parse;
use serde_json::{json, Value};
use std::path::Path;

const ZOO_JSON: &str = include_str!("testdata/visual_style_zoo_corpus.json");
const A11Y_JSON: &str = include_str!("testdata/a11y_conformance_corpus.json");

const B64_CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_CHARS[((triple >> 18) & 0x3F) as usize] as char);
        out.push(B64_CHARS[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            B64_CHARS[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 { B64_CHARS[(triple & 0x3F) as usize] as char } else { '=' });
    }
    out
}

fn compile(id: &str, tsx: &str) -> Vec<u8> {
    aether_compiler::compile_str(tsx).unwrap_or_else(|e| panic!("case {id} does not compile:\n{e}"))
}

// ---------------------------------------------------------------------------
// Visual Style Zoo
// ---------------------------------------------------------------------------

/// The style feature a zoo case must actually lower to, so a case cannot silently go blank
/// because the compiler dropped its CSS.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Feature {
    Background,
    Gradient,
    Border,
    Outline,
    Radius,
    Clip,
    Shadow,
    Transform,
    Opacity,
    Svg,
}

struct ZooCase {
    id: &'static str,
    category: &'static str,
    description: &'static str,
    dir: &'static str,
    page_bg: &'static str,
    gap: u32,
    features: &'static [Feature],
    /// Eight rows of swatch JSX.
    rows: Vec<Vec<String>>,
}

/// A `w`x`h` swatch with `style` (a JS object body) and optional children.
fn sw(w: u32, h: u32, style: &str, children: &str) -> String {
    if children.is_empty() {
        format!("<div style={{{{width: '{w}px', height: '{h}px', {style}}}}} />")
    } else {
        format!("<div style={{{{width: '{w}px', height: '{h}px', {style}}}}}>{children}</div>")
    }
}

/// The default 72x56 swatch.
fn s(style: &str) -> String {
    sw(72, 56, style, "")
}

fn rows_of(styles: &[&str]) -> Vec<Vec<String>> {
    assert_eq!(styles.len(), 32, "eight rows of four swatches");
    styles.chunks(4).map(|r| r.iter().map(|st| s(st)).collect()).collect()
}

/// `swatch` with an `id` attribute on its outermost element, so the layout-bounds tests can
/// measure it.
fn with_id(swatch: &str, id: &str) -> String {
    let tag_end = swatch.find(|ch: char| ch == ' ' || ch == '>').expect("swatch is an element");
    format!("{} id=\"{id}\"{}", &swatch[..tag_end], &swatch[tag_end..])
}

fn zoo_tsx(c: &ZooCase) -> String {
    let rows: String = c
        .rows
        .iter()
        .enumerate()
        .map(|(r, row)| {
            let swatches: String =
                row.iter().enumerate().map(|(i, sw)| with_id(sw, &format!("s{r}{i}"))).collect();
            format!(
                "          <HStack id=\"row{r}\" style={{{{gap: {}}}}}>{swatches}</HStack>\n",
                c.gap
            )
        })
        .collect();
    format!(
        r#"export default function VisualStyleZoo(props: any) {{
  return (
    <main dir="{dir}" style={{{{width: '360px', height: '640px', backgroundColor: '{bg}'}}}}>
      <ScrollView id="zoo-scroll" style={{{{flexDirection: 'column', width: '360px', height: '640px'}}}}>
        <VStack style={{{{padding: 12, gap: {gap}}}}}>
{rows}        </VStack>
      </ScrollView>
    </main>
  );
}}
"#,
        dir = c.dir,
        bg = c.page_bg,
        gap = c.gap,
        rows = rows
    )
}

const PALETTE: [&str; 32] = [
    "#ef4444", "#f97316", "#f59e0b", "#eab308", "#84cc16", "#22c55e", "#10b981", "#14b8a6",
    "#06b6d4", "#0ea5e9", "#3b82f6", "#6366f1", "#8b5cf6", "#a855f7", "#d946ef", "#ec4899",
    "#f43f5e", "#7f1d1d", "#7c2d12", "#713f12", "#365314", "#14532d", "#134e4a", "#164e63",
    "#1e3a8a", "#312e81", "#4c1d95", "#701a75", "#000000", "#334155", "#94a3b8", "#ffffff",
];

fn zoo_cases() -> Vec<ZooCase> {
    use Feature::*;
    let mut cases = Vec::new();

    // 1. Backgrounds & gradients.
    let solid: Vec<String> = PALETTE.iter().map(|c| format!("backgroundColor: '{c}'")).collect();
    cases.push(ZooCase {
        id: "bg_solid_palette",
        category: "backgrounds",
        description: "32 opaque solid background colors, black and white included.",
        dir: "ltr",
        page_bg: "#e2e8f0",
        gap: 12,
        features: &[Background],
        rows: rows_of(&solid.iter().map(String::as_str).collect::<Vec<_>>()),
    });
    let alphas = ["0.15", "0.35", "0.6", "0.85"];
    let bases = ["239, 68, 68", "34, 197, 94", "59, 130, 246", "0, 0, 0"];
    let mut translucent = Vec::new();
    for (i, base) in bases.iter().enumerate() {
        for row_bg in ["#ffffff", "#0f172a"] {
            let _ = i;
            for a in alphas {
                translucent.push(format!(
                    "backgroundColor: 'rgba({base}, {a})', border: '0px solid {row_bg}'"
                ));
            }
        }
    }
    cases.push(ZooCase {
        id: "bg_translucent",
        category: "backgrounds",
        description: "Translucent rgba backgrounds at four alphas, composited over the page.",
        dir: "ltr",
        page_bg: "#fde68a",
        gap: 12,
        features: &[Background],
        rows: rows_of(&translucent.iter().map(String::as_str).collect::<Vec<_>>()),
    });
    let angles = ["0deg", "45deg", "90deg", "135deg", "180deg", "225deg", "270deg", "315deg"];
    let pairs = [
        ("#ef4444", "#3b82f6"),
        ("#22c55e", "#a855f7"),
        ("#f59e0b", "#0f172a"),
        ("#ffffff", "#ec4899"),
    ];
    let mut linear = Vec::new();
    for a in angles {
        for (from, to) in pairs {
            linear.push(format!("background: 'linear-gradient({a}, {from}, {to})'"));
        }
    }
    cases.push(ZooCase {
        id: "bg_linear_angles",
        category: "backgrounds",
        description: "Two-stop linear gradients at 0, 45, 90, ... 315 degrees.",
        dir: "ltr",
        page_bg: "#e2e8f0",
        gap: 12,
        features: &[Gradient],
        rows: rows_of(&linear.iter().map(String::as_str).collect::<Vec<_>>()),
    });
    let mut multi = Vec::new();
    let multis = [
        "linear-gradient(90deg, #ef4444 0%, #f59e0b 33%, #22c55e 66%, #3b82f6 100%)",
        "linear-gradient(180deg, #0f172a 0%, #0f172a 50%, #f8fafc 50%, #f8fafc 100%)",
        "linear-gradient(45deg, #a855f7 20%, #ec4899 80%)",
        "linear-gradient(135deg, rgba(14, 165, 233, 0) 0%, rgba(14, 165, 233, 1) 100%)",
        "radial-gradient(circle, #fde047 0%, #ea580c 100%)",
        "radial-gradient(circle, #ffffff 0%, #ffffff 30%, #1e3a8a 100%)",
        "radial-gradient(#22c55e, #14532d)",
        "radial-gradient(circle, rgba(0, 0, 0, 0.8) 0%, rgba(0, 0, 0, 0) 100%)",
    ];
    for g in multis {
        for _ in 0..4 {
            multi.push(format!("background: '{g}'"));
        }
    }
    cases.push(ZooCase {
        id: "bg_multistop_radial",
        category: "backgrounds",
        description:
            "Multi-stop and hard-stop linear gradients, transparent stops, and radial gradients.",
        dir: "ltr",
        page_bg: "#e2e8f0",
        gap: 12,
        features: &[Gradient],
        rows: rows_of(&multi.iter().map(String::as_str).collect::<Vec<_>>()),
    });

    // 2. Borders & outlines.
    let mut borders = Vec::new();
    for style in ["solid", "dashed", "dotted", "solid"] {
        for w in [1, 2, 4, 8] {
            borders.push(format!("backgroundColor: '#ffffff', border: '{w}px {style} #1d4ed8'"));
        }
    }
    for style in ["dashed", "dotted", "solid", "dashed"] {
        for w in [3, 6, 10, 14] {
            borders.push(format!("backgroundColor: '#fef9c3', border: '{w}px {style} #b91c1c'"));
        }
    }
    cases.push(ZooCase {
        id: "border_styles_widths",
        category: "borders",
        description: "Uniform solid, dashed and dotted borders from 1 to 14 dp.",
        dir: "ltr",
        page_bg: "#e2e8f0",
        gap: 12,
        features: &[Border],
        rows: rows_of(&borders.iter().map(String::as_str).collect::<Vec<_>>()),
    });
    let edges = [
        "borderTop: '8px solid #ef4444'",
        "borderRight: '8px solid #22c55e'",
        "borderBottom: '8px solid #3b82f6'",
        "borderLeft: '8px solid #f59e0b'",
        "borderTop: '2px solid #0f172a', borderBottom: '10px solid #0f172a'",
        "borderLeft: '12px solid #a855f7', borderRight: '2px solid #a855f7'",
        "borderTop: '4px solid #ef4444', borderRight: '6px solid #22c55e', borderBottom: '8px solid #3b82f6', borderLeft: '10px solid #f59e0b'",
        "borderTop: '6px dashed #be123c', borderBottom: '6px dotted #1e40af'",
    ];
    let mut per_edge = Vec::new();
    for e in edges {
        for bg in ["#ffffff", "#f1f5f9", "#fff7ed", "#ecfeff"] {
            per_edge.push(format!("backgroundColor: '{bg}', {e}"));
        }
    }
    cases.push(ZooCase {
        id: "border_per_edge",
        category: "borders",
        description: "Per-edge physical border widths, colors and styles.",
        dir: "ltr",
        page_bg: "#cbd5e1",
        gap: 12,
        features: &[Border],
        rows: rows_of(&per_edge.iter().map(String::as_str).collect::<Vec<_>>()),
    });
    let logical = [
        "borderInlineStart: '12px solid #0369a1'",
        "borderInlineEnd: '12px solid #be185d'",
        "borderInlineStart: '16px solid #15803d', borderInlineEnd: '2px solid #94a3b8'",
        "borderInlineStart: '4px solid #f59e0b', borderTop: '4px solid #f59e0b'",
    ];
    let mut logical_styles = Vec::new();
    for _ in 0..8 {
        for l in logical {
            logical_styles.push(format!("backgroundColor: '#ffffff', {l}"));
        }
    }
    for (id, dir, desc) in [
        ("border_logical_ltr", "ltr", "Logical inline-start / inline-end borders under LTR."),
        (
            "border_logical_rtl",
            "rtl",
            "Logical inline-start / inline-end borders under RTL (they and the row order mirror).",
        ),
    ] {
        cases.push(ZooCase {
            id,
            category: "borders",
            description: desc,
            dir,
            page_bg: "#e2e8f0",
            gap: 12,
            features: &[Border],
            rows: rows_of(&logical_styles.iter().map(String::as_str).collect::<Vec<_>>()),
        });
    }
    let mut outlines = Vec::new();
    for (w, off, color) in
        [(2, 0, "#ef4444"), (3, 2, "#2563eb"), (4, 4, "#16a34a"), (1, 3, "#0f172a")]
    {
        for bg in ["#ffffff", "#fef3c7", "#e0e7ff", "#fce7f3"] {
            outlines.push(sw(56, 40, &format!("backgroundColor: '{bg}', outline: '{w}px solid {color}', outlineOffset: '{off}px'"), ""));
        }
    }
    let outline_rows: Vec<Vec<String>> = outlines.chunks(4).map(|r| r.to_vec()).collect();
    let mut outline_rows8 = outline_rows.clone();
    outline_rows8.extend(outline_rows);
    cases.push(ZooCase {
        id: "outline_offset",
        category: "borders",
        description: "Outlines of 1 to 4 dp at outline offsets 0 to 4 dp.",
        dir: "ltr",
        page_bg: "#f8fafc",
        gap: 20,
        features: &[Outline],
        rows: outline_rows8,
    });

    // 3. Corner radii & clipping.
    let mut radii = Vec::new();
    for r in ["2px", "6px", "12px", "20px", "28px", "9999px", "50%", "16px"] {
        for c in ["#2563eb", "#16a34a", "#dc2626", "#7c3aed"] {
            radii.push(format!("backgroundColor: '{c}', borderRadius: '{r}'"));
        }
    }
    cases.push(ZooCase {
        id: "radius_uniform_pill",
        category: "radii",
        description: "Uniform corner radii, pill (9999px) and 50% circle/ellipse radii.",
        dir: "ltr",
        page_bg: "#f1f5f9",
        gap: 12,
        features: &[Radius],
        rows: rows_of(&radii.iter().map(String::as_str).collect::<Vec<_>>()),
    });
    let corners = [
        "borderTopLeftRadius: '24px'",
        "borderTopRightRadius: '24px'",
        "borderBottomRightRadius: '24px'",
        "borderBottomLeftRadius: '24px'",
        "borderTopLeftRadius: '28px', borderBottomRightRadius: '28px'",
        "borderTopRightRadius: '4px', borderBottomLeftRadius: '28px'",
        "borderRadius: '8px', border: '4px solid #0f172a'",
        "borderTopLeftRadius: '20px', borderTopRightRadius: '20px', border: '3px solid #f59e0b'",
    ];
    let mut corner_styles = Vec::new();
    for cr in corners {
        for c in ["#0ea5e9", "#f43f5e", "#84cc16", "#a855f7"] {
            corner_styles.push(format!("backgroundColor: '{c}', {cr}"));
        }
    }
    cases.push(ZooCase {
        id: "radius_per_corner",
        category: "radii",
        description: "Per-corner physical radii, alone and combined with borders.",
        dir: "ltr",
        page_bg: "#ffffff",
        gap: 12,
        features: &[Radius],
        rows: rows_of(&corner_styles.iter().map(String::as_str).collect::<Vec<_>>()),
    });
    let logical_corners = [
        "borderStartStartRadius: '24px'",
        "borderStartEndRadius: '24px'",
        "borderEndStartRadius: '24px'",
        "borderEndEndRadius: '24px'",
    ];
    let mut lc = Vec::new();
    for _ in 0..8 {
        for l in logical_corners {
            lc.push(format!("backgroundColor: '#0f766e', {l}"));
        }
    }
    for (id, dir, desc) in [
        (
            "radius_logical_ltr",
            "ltr",
            "Logical start-start / start-end / end-start / end-end radii under LTR.",
        ),
        (
            "radius_logical_rtl",
            "rtl",
            "Logical corner radii under RTL (start and end corners swap sides).",
        ),
    ] {
        cases.push(ZooCase {
            id,
            category: "radii",
            description: desc,
            dir,
            page_bg: "#f8fafc",
            gap: 12,
            features: &[Radius],
            rows: rows_of(&lc.iter().map(String::as_str).collect::<Vec<_>>()),
        });
    }
    let mut clip_rows = Vec::new();
    for r in 0..8 {
        let radius = [0, 8, 16, 28][r % 4];
        let row: Vec<String> = (0..4)
            .map(|i| {
                let child = format!(
                    "<div style={{{{width: '{}px', height: '{}px', marginLeft: '{}px', marginTop: '{}px', backgroundColor: '{}'}}}} />",
                    60 + 10 * i,
                    44 + 8 * i,
                    20 - 6 * i as i32,
                    16 - 4 * i as i32,
                    ["#dc2626", "#2563eb", "#16a34a", "#9333ea"][i]
                );
                sw(72, 56, &format!("backgroundColor: '#fde68a', borderRadius: '{radius}px', overflow: 'hidden'"), &child)
            })
            .collect();
        clip_rows.push(row);
    }
    cases.push(ZooCase {
        id: "overflow_clip_rounded",
        category: "radii",
        description:
            "overflow: hidden clips an oversized, offset child to square and rounded parents.",
        dir: "ltr",
        page_bg: "#e2e8f0",
        gap: 12,
        features: &[Clip, Radius],
        rows: clip_rows,
    });

    for (id, dir, desc) in [
        (
            "overflow_clip_logical_ltr",
            "ltr",
            "overflow: hidden clips a child offset by a logical inline-start margin, under LTR.",
        ),
        (
            "overflow_clip_logical_rtl",
            "rtl",
            "The logical-margin clip case under RTL: the child's offset and the row order mirror.",
        ),
    ] {
        let mut rows = Vec::new();
        for r in 0..8 {
            let radius = [0, 10, 20, 9999][r % 4];
            let row: Vec<String> = (0..4)
                .map(|i| {
                    let child = format!(
                        "<div style={{{{width: '64px', height: '40px', marginInlineStart: '{}px', marginTop: '{}px', backgroundColor: '{}'}}}} />",
                        8 + 8 * i,
                        8 + 2 * i,
                        ["#0f766e", "#b45309", "#1d4ed8", "#be123c"][i]
                    );
                    sw(72, 56, &format!("backgroundColor: '#e0f2fe', borderRadius: '{radius}px', overflow: 'hidden', borderInlineStart: '6px solid #0c4a6e'"), &child)
                })
                .collect();
            rows.push(row);
        }
        cases.push(ZooCase {
            id,
            category: "radii",
            description: desc,
            dir,
            page_bg: "#f1f5f9",
            gap: 12,
            features: &[Clip, Radius, Border],
            rows,
        });
    }

    // 4. Box shadows.
    let shadows = [
        "0 2px 4px rgba(0, 0, 0, 0.35)",
        "0 6px 12px rgba(0, 0, 0, 0.3)",
        "4px 4px 0 #0f172a",
        "-6px 6px 10px rgba(37, 99, 235, 0.55)",
        "0 0 0 4px #f43f5e",
        "0 10px 20px -6px rgba(0, 0, 0, 0.6)",
        "0 0 16px rgba(234, 88, 12, 0.8)",
        "8px 0 0 rgba(22, 163, 74, 0.7)",
    ];
    let mut shadow_styles = Vec::new();
    for sh in shadows {
        for r in ["0px", "8px", "16px", "9999px"] {
            shadow_styles.push(format!(
                "backgroundColor: '#ffffff', borderRadius: '{r}', boxShadow: '{sh}'"
            ));
        }
    }
    cases.push(ZooCase {
        id: "shadow_single",
        category: "shadows",
        description: "Single box shadows: offsets, blur radii, spread rings and translucent colors on square to pill shapes.",
        dir: "ltr",
        page_bg: "#e2e8f0",
        gap: 16,
        features: &[Shadow],
        rows: rows_of(&shadow_styles.iter().map(String::as_str).collect::<Vec<_>>()),
    });
    let stacked = [
        "0 1px 2px rgba(0, 0, 0, 0.3), 0 6px 12px rgba(30, 64, 175, 0.35)",
        "0 0 0 2px #ffffff, 0 0 0 5px #2563eb",
        "inset 0 0 0 6px #22c55e",
        "inset 0 6px 8px rgba(0, 0, 0, 0.45)",
        "inset 4px 4px 0 #f59e0b, 4px 4px 0 #0f172a",
        "0 4px 0 #9a3412, inset 0 -4px 0 rgba(0, 0, 0, 0.25)",
        "inset 0 0 12px rgba(168, 85, 247, 0.9)",
        "0 0 0 3px rgba(244, 63, 94, 0.5), 0 8px 16px rgba(0, 0, 0, 0.3)",
    ];
    let mut stacked_styles = Vec::new();
    for sh in stacked {
        for (r, bg) in
            [("0px", "#ffffff"), ("10px", "#ffffff"), ("20px", "#fef3c7"), ("9999px", "#e0f2fe")]
        {
            stacked_styles
                .push(format!("backgroundColor: '{bg}', borderRadius: '{r}', boxShadow: '{sh}'"));
        }
    }
    cases.push(ZooCase {
        id: "shadow_stacked_inset",
        category: "shadows",
        description: "Stacked shadows, focus rings and inset shadows.",
        dir: "ltr",
        page_bg: "#f1f5f9",
        gap: 16,
        features: &[Shadow],
        rows: rows_of(&stacked_styles.iter().map(String::as_str).collect::<Vec<_>>()),
    });

    // 5. Transforms & opacity.
    let transforms_a = [
        "scale(0.5)",
        "scale(0.75)",
        "scale(1.15)",
        "scale(0.6, 1)",
        "rotate(10deg)",
        "rotate(30deg)",
        "rotate(45deg)",
        "rotate(-20deg)",
        "rotate(90deg)",
        "rotate(180deg)",
        "scale(0.8) rotate(15deg)",
        "rotate(-45deg) scale(0.7)",
        "scaleX(-1)",
        "scaleY(0.5)",
        "scale(1, 0.4)",
        "rotate(5deg)",
    ];
    let mut ta = Vec::new();
    for t in transforms_a {
        for c in ["#2563eb", "#db2777"] {
            ta.push(format!(
                "backgroundColor: '{c}', borderTop: '10px solid #0f172a', transform: '{t}'"
            ));
        }
    }
    cases.push(ZooCase {
        id: "transform_scale_rotate",
        category: "transforms",
        description:
            "scale and rotate transforms about the default (center) origin, alone and composed.",
        dir: "ltr",
        page_bg: "#f8fafc",
        gap: 12,
        features: &[Transform],
        rows: rows_of(&ta.iter().map(String::as_str).collect::<Vec<_>>()),
    });
    let transforms_b = [
        "translate(8px, 4px)",
        "translateX(-10px)",
        "translateY(12px)",
        "translate(-6px, -6px)",
        "skewX(12deg)",
        "skewX(-20deg)",
        "skewY(10deg)",
        "skewY(-15deg)",
    ];
    let origins = ["center", "top left", "bottom right", "top right"];
    let mut tb = Vec::new();
    for t in transforms_b {
        for o in origins {
            tb.push(format!("backgroundColor: '#16a34a', borderLeft: '10px solid #052e16', transform: '{t}', transformOrigin: '{o}'"));
        }
    }
    cases.push(ZooCase {
        id: "transform_translate_skew_origin",
        category: "transforms",
        description: "translate and skew transforms about four transform origins.",
        dir: "ltr",
        page_bg: "#ecfccb",
        gap: 12,
        features: &[Transform],
        rows: rows_of(&tb.iter().map(String::as_str).collect::<Vec<_>>()),
    });
    let mut rot_origin = Vec::new();
    for o in [
        "top left",
        "top right",
        "bottom left",
        "bottom right",
        "center",
        "left center",
        "right center",
        "center bottom",
    ] {
        for deg in ["15deg", "-15deg", "30deg", "-30deg"] {
            rot_origin.push(format!("backgroundColor: '#ea580c', borderBottom: '8px solid #431407', transform: 'rotate({deg}) scale(0.7)', transformOrigin: '{o}'"));
        }
    }
    cases.push(ZooCase {
        id: "transform_origin_rotate",
        category: "transforms",
        description: "Rotate+scale about eight transform-origin keywords.",
        dir: "ltr",
        page_bg: "#fff7ed",
        gap: 12,
        features: &[Transform],
        rows: rows_of(&rot_origin.iter().map(String::as_str).collect::<Vec<_>>()),
    });
    let mut opacity_rows = Vec::new();
    for r in 0..8 {
        let outer = ["1", "0.8", "0.6", "0.4"][r % 4];
        let row: Vec<String> = (0..4)
            .map(|i| {
                let inner_op = ["1", "0.75", "0.5", "0.25"][i];
                let child = format!(
                    "<div style={{{{width: '40px', height: '28px', marginLeft: '16px', marginTop: '14px', backgroundColor: '#1d4ed8', opacity: {inner_op}}}}} />"
                );
                let bg = if r < 4 { "#f43f5e" } else { "#0f172a" };
                sw(72, 56, &format!("backgroundColor: '{bg}', opacity: {outer}"), &child)
            })
            .collect();
        opacity_rows.push(row);
    }
    cases.push(ZooCase {
        id: "opacity_nested",
        category: "transforms",
        description: "Nested opacity: a translucent child inside a translucent parent multiplies.",
        dir: "ltr",
        page_bg: "#fefce8",
        gap: 12,
        features: &[Opacity],
        rows: opacity_rows,
    });

    // 6. SVG primitives.
    let svg = |body: &str, vb: &str| -> String {
        format!("<svg width=\"72\" height=\"56\" viewBox=\"{vb}\">{body}</svg>")
    };
    let shapes = [
        svg("<path d=\"M4 52 L36 4 L68 52 Z\" fill=\"#2563eb\" />", "0 0 72 56"),
        svg("<circle cx=\"36\" cy=\"28\" r=\"22\" fill=\"#16a34a\" />", "0 0 72 56"),
        svg("<rect x=\"8\" y=\"8\" width=\"56\" height=\"40\" rx=\"8\" fill=\"#dc2626\" />", "0 0 72 56"),
        svg("<polygon points=\"36,4 68,28 36,52 4,28\" fill=\"#9333ea\" />", "0 0 72 56"),
        svg("<circle cx=\"36\" cy=\"28\" r=\"20\" fill=\"none\" stroke=\"#0f172a\" strokeWidth=\"6\" />", "0 0 72 56"),
        svg("<rect x=\"10\" y=\"10\" width=\"52\" height=\"36\" fill=\"#fde047\" stroke=\"#a16207\" strokeWidth=\"4\" />", "0 0 72 56"),
        svg("<line x1=\"6\" y1=\"50\" x2=\"66\" y2=\"6\" stroke=\"#0891b2\" strokeWidth=\"8\" />", "0 0 72 56"),
        svg("<path d=\"M6 28 Q36 -8 66 28 T66 50\" fill=\"none\" stroke=\"#e11d48\" strokeWidth=\"5\" />", "0 0 72 56"),
    ];
    let mut svg_rows = Vec::new();
    for r in 0..8 {
        svg_rows.push((0..4).map(|i| shapes[(r + i) % 8].clone()).collect::<Vec<_>>());
    }
    cases.push(ZooCase {
        id: "svg_shapes",
        category: "svg",
        description: "SVG path, circle, rect (rounded), polygon, line and quadratic path, filled and stroked.",
        dir: "ltr",
        page_bg: "#ffffff",
        gap: 12,
        features: &[Svg],
        rows: svg_rows,
    });
    let grad = [
        svg("<defs><linearGradient id=\"g1\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"0\"><stop offset=\"0\" stopColor=\"#f97316\" /><stop offset=\"1\" stopColor=\"#7c3aed\" /></linearGradient></defs><rect x=\"0\" y=\"0\" width=\"72\" height=\"56\" fill=\"url(#g1)\" />", "0 0 72 56"),
        svg("<defs><linearGradient id=\"g2\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\"><stop offset=\"0\" stopColor=\"#22c55e\" /><stop offset=\"1\" stopColor=\"#0f172a\" /></linearGradient></defs><circle cx=\"36\" cy=\"28\" r=\"24\" fill=\"url(#g2)\" />", "0 0 72 56"),
        svg("<path d=\"M12 2 L22 22 L2 22 Z\" fill=\"#0284c7\" />", "0 0 24 24"),
        svg("<circle cx=\"12\" cy=\"12\" r=\"10\" fill=\"#be123c\" /><circle cx=\"12\" cy=\"12\" r=\"4\" fill=\"#ffffff\" />", "0 0 24 24"),
    ];
    let mut grad_rows = Vec::new();
    for r in 0..8 {
        grad_rows.push((0..4).map(|i| grad[(r + i) % 4].clone()).collect::<Vec<_>>());
    }
    cases.push(ZooCase {
        id: "svg_gradient_viewbox",
        category: "svg",
        description: "SVG linearGradient fills and viewBox scaling (24x24 icons drawn into 72x56).",
        dir: "ltr",
        page_bg: "#f8fafc",
        gap: 12,
        features: &[Svg],
        rows: grad_rows,
    });
    let strokes = [
        svg("<line x1=\"8\" y1=\"28\" x2=\"64\" y2=\"28\" stroke=\"#0f172a\" strokeWidth=\"10\" strokeLinecap=\"butt\" />", "0 0 72 56"),
        svg("<line x1=\"8\" y1=\"28\" x2=\"64\" y2=\"28\" stroke=\"#0f172a\" strokeWidth=\"10\" strokeLinecap=\"round\" />", "0 0 72 56"),
        svg("<line x1=\"8\" y1=\"28\" x2=\"64\" y2=\"28\" stroke=\"#0f172a\" strokeWidth=\"10\" strokeLinecap=\"square\" />", "0 0 72 56"),
        svg("<line x1=\"4\" y1=\"28\" x2=\"68\" y2=\"28\" stroke=\"#2563eb\" strokeWidth=\"6\" strokeDasharray=\"8 4\" />", "0 0 72 56"),
        svg("<rect x=\"6\" y=\"6\" width=\"60\" height=\"44\" fill=\"none\" stroke=\"#16a34a\" strokeWidth=\"4\" strokeDasharray=\"10 6\" />", "0 0 72 56"),
        svg("<path d=\"M4 4 H68 V52 H4 Z M20 16 H52 V40 H20 Z\" fill=\"#9333ea\" fillRule=\"evenodd\" />", "0 0 72 56"),
        svg("<path d=\"M4 4 H68 V52 H4 Z M20 16 H52 V40 H20 Z\" fill=\"#9333ea\" fillRule=\"nonzero\" />", "0 0 72 56"),
        svg("<polyline points=\"4,48 20,12 36,44 52,8 68,40\" fill=\"none\" stroke=\"#ea580c\" strokeWidth=\"5\" strokeLinejoin=\"round\" />", "0 0 72 56"),
    ];
    let mut stroke_rows = Vec::new();
    for r in 0..8 {
        stroke_rows.push((0..4).map(|i| strokes[(r * 4 + i) % 8].clone()).collect::<Vec<_>>());
    }
    cases.push(ZooCase {
        id: "svg_stroke_dash_cap_fillrule",
        category: "svg",
        description: "SVG stroke-linecap (butt/round/square), stroke-dasharray, fill-rule evenodd vs nonzero, linejoin.",
        dir: "ltr",
        page_bg: "#ffffff",
        gap: 12,
        features: &[Svg],
        rows: stroke_rows,
    });
    cases
}

/// Which `Feature`s appear anywhere under `node`, and whether any node carries text.
fn scan_features(node: UINodeView<'_>, found: &mut Vec<Feature>, text: &mut Vec<String>) {
    use Feature::*;
    let mut add = |f: Feature| {
        if !found.contains(&f) {
            found.push(f);
        }
    };
    let ls = node.layout_style();
    if ls.has_background_color() {
        add(Background);
    }
    if ls.has_background_gradient() {
        add(Gradient);
    }
    if ls.has_border() || ls.has_border_sides() {
        add(Border);
    }
    if ls.has_outline() {
        add(Outline);
    }
    if ls.has_radius() {
        add(Radius);
    }
    if matches!(ls.overflow(), layout_rust_proto::OverflowMode::Hidden) {
        add(Clip);
    }
    if !ls.box_shadows().is_empty() {
        add(Shadow);
    }
    if ls.has_transform() {
        add(Transform);
    }
    if ls.has_opacity() {
        add(Opacity);
    }
    if node.has_svg_element() || node.r#type() == NodeType::Svg {
        add(Svg);
    }
    let t = node.text_value().to_str().unwrap_or("");
    if node.r#type() == NodeType::Text || !t.trim().is_empty() {
        text.push(node.id().to_str().unwrap_or("?").to_string());
    }
    for child in node.children() {
        scan_features(child, found, text);
    }
}

fn build_zoo_corpus() -> Value {
    let mut cases = Vec::new();
    let mut ids = std::collections::BTreeSet::new();
    for c in zoo_cases() {
        assert!(ids.insert(c.id), "duplicate zoo case {}", c.id);
        assert_eq!(c.rows.len(), 8, "{}: eight rows, so the lazy list unwraps into items", c.id);
        let pb = compile(c.id, &zoo_tsx(&c));
        let screen = UIScreen::parse(&pb).expect("parse zoo screen");
        let mut found = Vec::new();
        let mut text = Vec::new();
        scan_features(screen.root(), &mut found, &mut text);
        for f in c.features {
            assert!(found.contains(f), "{}: no node lowered {f:?}; found {found:?}", c.id);
        }
        assert!(text.is_empty(), "{}: the zoo is text-free, but {text:?} carry text", c.id);
        cases.push(json!({
            "id": c.id,
            "category": c.category,
            "description": c.description,
            "dir": c.dir,
            "screen_pb_base64": base64_encode(&pb),
        }));
    }
    json!({
        "version": 1,
        "viewport": [360, 640],
        "cases": cases,
    })
}

// ---------------------------------------------------------------------------
// Accessibility conformance corpus
// ---------------------------------------------------------------------------

/// One node's normalized accessibility, as both platforms' extractors emit it.
struct A11yNode {
    node_id: &'static str,
    role: &'static str,
    label: &'static str,
    value: &'static str,
    heading: bool,
    states: &'static [&'static str],
    custom_actions: &'static [&'static str],
}

const fn node(node_id: &'static str, role: &'static str, label: &'static str) -> A11yNode {
    A11yNode { node_id, role, label, value: "", heading: false, states: &[], custom_actions: &[] }
}

struct A11yCase {
    id: &'static str,
    description: &'static str,
    /// The subject nodes, as JSX, laid out one per lazy list item. A node named by its text is a
    /// text element (`p`, `h1`, ...), so the name is its own text on every platform and in the
    /// flat canvas, not text a screen reader gathers from children.
    items: &'static [&'static str],
    expected: Vec<A11yNode>,
    /// Test ids that must be absent from the accessibility tree (hidden / inert subtrees).
    absent: &'static [&'static str],
}

fn a11y_tsx(c: &A11yCase) -> String {
    let mut items: Vec<String> = c.items.iter().map(|s| format!("          {s}\n")).collect();
    // Fillers so the list has at least eight items and the flat canvas path is eligible.
    let mut i = 0;
    while items.len() < 8 {
        items.push(format!(
            "          <div id=\"filler-{i}\" style={{{{height: '8px', backgroundColor: '#e2e8f0'}}}} />\n"
        ));
        i += 1;
    }
    format!(
        r#"export default function A11yCase(props: any) {{
  return (
    <main style={{{{width: '360px', height: '640px', backgroundColor: '#ffffff'}}}}>
      <ScrollView id="a11y-scroll" style={{{{flexDirection: 'column', width: '360px', height: '640px'}}}}>
        <VStack style={{{{padding: 12, gap: 8}}}}>
{items}        </VStack>
      </ScrollView>
    </main>
  );
}}
"#,
        items = items.concat()
    )
}

fn a11y_cases() -> Vec<A11yCase> {
    vec![
        A11yCase {
            id: "headings_h1_h6",
            description: "h1..h6 are headings (TalkBack heading / VoiceOver header trait) labelled by their text.",
            items: &[
                "<h1 data-testid=\"h1\">Heading one</h1>",
                "<h2 data-testid=\"h2\">Heading two</h2>",
                "<h3 data-testid=\"h3\">Heading three</h3>",
                "<h4 data-testid=\"h4\">Heading four</h4>",
                "<h5 data-testid=\"h5\">Heading five</h5>",
                "<h6 data-testid=\"h6\">Heading six</h6>",
                "<p data-testid=\"role-heading\" role=\"heading\" aria-level=\"2\">Role heading</p>",
            ],
            expected: vec![
                A11yNode { heading: true, ..node("h1", "heading", "Heading one") },
                A11yNode { heading: true, ..node("h2", "heading", "Heading two") },
                A11yNode { heading: true, ..node("h3", "heading", "Heading three") },
                A11yNode { heading: true, ..node("h4", "heading", "Heading four") },
                A11yNode { heading: true, ..node("h5", "heading", "Heading five") },
                A11yNode { heading: true, ..node("h6", "heading", "Heading six") },
                A11yNode { heading: true, ..node("role-heading", "heading", "Role heading") },
            ],
            absent: &[],
        },
        A11yCase {
            id: "interactive_roles",
            description: "Buttons, links, checkboxes, switches, sliders and tabs expose their role and name.",
            items: &[
                "<button data-testid=\"btn\">Save</button>",
                "<a data-testid=\"link\" href=\"https://example.com/docs\">Docs</a>",
                "<input data-testid=\"checkbox\" type=\"checkbox\" aria-label=\"Agree\" />",
                "<input data-testid=\"switch\" type=\"checkbox\" role=\"switch\" aria-label=\"Wi-Fi\" />",
                "<input data-testid=\"slider\" type=\"range\" min=\"0\" max=\"100\" value=\"40\" aria-label=\"Volume\" />",
                "<p data-testid=\"tab\" role=\"tab\" aria-selected=\"true\">Overview</p>",
                "<div data-testid=\"role-button\" role=\"button\" aria-label=\"Close\" />",
            ],
            expected: vec![
                node("btn", "button", "Save"),
                node("link", "link", "Docs"),
                node("checkbox", "checkbox", "Agree"),
                node("switch", "switch", "Wi-Fi"),
                node("slider", "slider", "Volume"),
                A11yNode { states: &["selected"], ..node("tab", "tab", "Overview") },
                node("role-button", "button", "Close"),
            ],
            absent: &[],
        },
        A11yCase {
            id: "states",
            description: "disabled, checked, selected and expanded states; aria-hidden and inert subtrees leave the tree.",
            items: &[
                "<button data-testid=\"disabled-btn\" disabled>Submit</button>",
                "<input data-testid=\"checked-box\" type=\"checkbox\" checked aria-label=\"Remember me\" />",
                "<p data-testid=\"selected-option\" role=\"option\" aria-selected=\"true\">Blue</p>",
                "<button data-testid=\"expanded-btn\" aria-expanded=\"true\">Details</button>",
                "<button data-testid=\"collapsed-btn\" aria-expanded=\"false\">More</button>",
                "<div aria-hidden=\"true\"><button data-testid=\"hidden-btn\">Hidden</button></div>",
                "<div inert><button data-testid=\"inert-btn\">Inert</button></div>",
            ],
            expected: vec![
                A11yNode { states: &["disabled"], ..node("disabled-btn", "button", "Submit") },
                A11yNode { states: &["checked"], ..node("checked-box", "checkbox", "Remember me") },
                A11yNode { states: &["selected"], ..node("selected-option", "", "Blue") },
                A11yNode { value: "Expanded", states: &["expanded"], ..node("expanded-btn", "button", "Details") },
                A11yNode { value: "Collapsed", states: &["collapsed"], ..node("collapsed-btn", "button", "More") },
            ],
            absent: &["hidden-btn", "inert-btn"],
        },
        A11yCase {
            id: "live_regions",
            description: "aria-live polite and assertive regions keep their text label.",
            items: &[
                "<p data-testid=\"live-polite\" aria-live=\"polite\">Saved</p>",
                "<p data-testid=\"live-assertive\" aria-live=\"assertive\">Connection lost</p>",
            ],
            expected: vec![
                A11yNode { states: &["live-polite"], ..node("live-polite", "", "Saved") },
                A11yNode { states: &["live-assertive"], ..node("live-assertive", "", "Connection lost") },
            ],
            absent: &[],
        },
        A11yCase {
            id: "labels_and_hints",
            description: "aria-label overrides shown text for the name; image alt text names an image.",
            items: &[
                "<button data-testid=\"labelled-btn\" aria-label=\"Delete item\">X</button>",
                "<div data-testid=\"labelled-div\" aria-label=\"Status panel\" role=\"group\"><p>Ready</p></div>",
                "<img data-testid=\"img\" src=\"https://example.com/a.png\" alt=\"Company logo\" style={{width: '48px', height: '48px'}} />",
            ],
            expected: vec![
                node("labelled-btn", "button", "Delete item"),
                node("labelled-div", "", "Status panel"),
                node("img", "image", "Company logo"),
            ],
            absent: &[],
        },
        A11yCase {
            id: "multi_link_runs",
            description: "A paragraph with two inline links exposes one custom action per link.",
            items: &[
                "<p data-testid=\"links-p\">Read the <a href=\"https://example.com/terms\">terms</a> and the <a href=\"https://example.com/privacy\">privacy policy</a>.</p>",
            ],
            expected: vec![A11yNode {
                custom_actions: &["privacy policy", "terms"],
                ..node("links-p", "", "Read the terms and the privacy policy.")
            }],
            absent: &[],
        },
    ]
}

fn build_a11y_corpus() -> Value {
    let mut cases = Vec::new();
    let mut ids = std::collections::BTreeSet::new();
    for c in a11y_cases() {
        assert!(ids.insert(c.id), "duplicate a11y case {}", c.id);
        let pb = compile(c.id, &a11y_tsx(&c));
        let screen = UIScreen::parse(&pb).expect("parse a11y screen");
        let mut test_ids = Vec::new();
        collect_test_ids(screen.root(), &mut test_ids);
        let mut node_ids = std::collections::BTreeSet::new();
        let expected: Vec<Value> = c
            .expected
            .iter()
            .map(|n| {
                assert!(node_ids.insert(n.node_id), "{}: duplicate node {}", c.id, n.node_id);
                assert!(
                    test_ids.iter().any(|t| t == n.node_id),
                    "{}: no node has data-testid {} (found {test_ids:?})",
                    c.id,
                    n.node_id
                );
                let mut states: Vec<&str> = n.states.to_vec();
                states.sort_unstable();
                let mut actions: Vec<&str> = n.custom_actions.to_vec();
                actions.sort_unstable();
                json!({
                    "nodeId": n.node_id,
                    "role": n.role,
                    "label": n.label,
                    "value": n.value,
                    "heading": n.heading,
                    "states": states,
                    "customActions": actions,
                })
            })
            .collect();
        for a in c.absent {
            assert!(
                test_ids.iter().any(|t| t == a),
                "{}: absent node {a} is not in the screen",
                c.id
            );
        }
        cases.push(json!({
            "id": c.id,
            "description": c.description,
            "screen_pb_base64": base64_encode(&pb),
            "expected": expected,
            "absent": c.absent,
        }));
    }
    json!({
        "version": 1,
        "schema": {
            "nodeId": "the node's data-testid (UINode.test_id)",
            "role": "button | link | checkbox | switch | radio | slider | tab | image | heading | combobox | '' (none)",
            "label": "the accessible name (contentDescription or text / accessibilityLabel)",
            "value": "the state text (stateDescription / accessibilityValue), '' when none",
            "heading": "TalkBack heading / VoiceOver header trait; neither platform API exposes the level",
            "states": "sorted subset of checked, collapsed, disabled, expanded, live-assertive, live-polite, selected",
            "customActions": "sorted custom action labels (one per inline link)",
        },
        "cases": cases,
    })
}

fn collect_test_ids(node: UINodeView<'_>, out: &mut Vec<String>) {
    let t = node.test_id().to_str().unwrap_or("");
    if !t.is_empty() {
        out.push(t.to_string());
    }
    for child in node.children() {
        collect_test_ids(child, out);
    }
}

// ---------------------------------------------------------------------------
// The check
// ---------------------------------------------------------------------------

fn write_out(name: &str, value: &Value) -> Vec<String> {
    let text = serde_json::to_string_pretty(value).unwrap() + "\n";
    let mut written = Vec::new();
    for var in ["AETHER_PARITY_CORPORA_OUT_DIR", "TEST_UNDECLARED_OUTPUTS_DIR"] {
        if let Ok(dir) = std::env::var(var) {
            let path = Path::new(&dir).join(name);
            std::fs::write(&path, &text).expect("write corpus");
            written.push(path.display().to_string());
        }
    }
    written
}

#[test]
fn parity_corpora_are_up_to_date() {
    let update =
        std::env::var_os("AETHER_UPDATE_PARITY_CORPORA").is_some_and(|v| !v.is_empty() && v != "0");
    let mut stale = Vec::new();
    for (name, checked_in, generated) in [
        ("visual_style_zoo_corpus.json", ZOO_JSON, build_zoo_corpus()),
        ("a11y_conformance_corpus.json", A11Y_JSON, build_a11y_corpus()),
    ] {
        let parsed: Value = serde_json::from_str(checked_in).unwrap_or(Value::Null);
        if update || parsed != generated {
            let written = write_out(name, &generated);
            if parsed != generated {
                stale.push(format!("{name} (regenerated copy: {written:?})"));
            }
        }
    }
    assert!(
        stale.is_empty(),
        "out of date; rerun with AETHER_UPDATE_PARITY_CORPORA=1 and copy the outputs into \
         conformance/testdata/: {stale:?}"
    );
}

#[test]
fn zoo_corpus_is_text_free_and_covers_every_category() {
    let corpus: Value = serde_json::from_str(ZOO_JSON).expect("zoo corpus is JSON");
    let cases = corpus["cases"].as_array().expect("cases");
    let categories: std::collections::BTreeSet<&str> =
        cases.iter().filter_map(|c| c["category"].as_str()).collect();
    assert_eq!(
        categories.into_iter().collect::<Vec<_>>(),
        vec!["backgrounds", "borders", "radii", "shadows", "svg", "transforms"]
    );
    assert!(cases.iter().any(|c| c["dir"] == "rtl"), "RTL logical cases are present");
    assert!(cases.len() >= 24, "{} zoo cases", cases.len());
}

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

//! Synthetic ground-truth validation for `aether_mock_inspect`.
//!
//! Generates random (fixed-seed) Aether TSX screens with known props, renders them with
//! `aether_render` at 1x/2x/3x, inspects the PNGs, and scores scale detection, surface
//! bounds/fills/radii, typography, stack layout, repeats, and token snapping. Also checks
//! that overlays are written.

use std::path::{Path, PathBuf};
use std::process::Command;

use aether_mock_inspect::ir::Node;
use aether_mock_inspect::{emit_overlay, inspect, InspectInputs, InspectOptions};

/// Resolves `rel` (relative to the project root, e.g. `tools/aether_render`) in runfiles,
/// deriving the workspace and package from the test environment.
fn runfile(rel: &str) -> PathBuf {
    let base = std::env::var("TEST_SRCDIR").expect("TEST_SRCDIR");
    let ws = std::env::var("TEST_WORKSPACE").unwrap_or_default();
    let bin = std::env::var("TEST_BINARY").expect("TEST_BINARY");
    // TEST_BINARY = <project>/tools/<test name>.
    let project = Path::new(&bin).parent().and_then(Path::parent).expect("project dir");
    Path::new(&base).join(ws).join(project).join(rel)
}

fn tmp(name: &str) -> PathBuf {
    let d = Path::new(&std::env::var("TEST_TMPDIR").unwrap_or_else(|_| "/tmp".into())).join(name);
    std::fs::create_dir_all(&d).unwrap();
    d
}

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[(self.next() % xs.len() as u64) as usize]
    }
    fn range(&mut self, lo: u32, hi: u32) -> u32 {
        lo + (self.next() % (hi - lo + 1) as u64) as u32
    }
}

const PALETTE: &[(&str, &str)] = &[
    ("surface-a", "#F1F5F9"),
    ("surface-b", "#E0F2FE"),
    ("surface-c", "#1E293B"),
    ("surface-d", "#FEF3C7"),
    ("accent", "#2563EB"),
    ("danger", "#DC2626"),
];
const TEXT_ON_LIGHT: &[(&str, &str)] = &[("text", "#0F172A"), ("text-muted", "#475569")];
const TEXT_ON_DARK: &str = "#F8FAFC";

#[derive(Debug, Clone)]
enum Item {
    Card { w: u32, h: u32, fill: &'static str, radius: u32, font: u32, weight: u16, color: &'static str },
    Pill { w: u32, fill: &'static str, font: u32, weight: u16, color: &'static str },
    Divider,
    List { count: u32, w: u32, h: u32, gap: u32, fill: &'static str },
}

struct Screen {
    pad: u32,
    gap: u32,
    items: Vec<Item>,
}

fn weight_css(w: u16) -> &'static str {
    match w {
        400 => "normal",
        500 => "500",
        _ => "bold",
    }
}

fn gen_screen(rng: &mut Lcg) -> Screen {
    let pad = rng.pick(&[12, 16, 20, 24]);
    let gap = rng.pick(&[8, 12, 16]);
    let n = rng.range(3, 5);
    let mut items = Vec::new();
    for _ in 0..n {
        let fill = rng.pick(PALETTE).1;
        let dark = fill == "#1E293B" || fill == "#2563EB" || fill == "#DC2626";
        let color = if dark { TEXT_ON_DARK } else { rng.pick(TEXT_ON_LIGHT).1 };
        let item = match rng.range(0, 3) {
            0 => Item::Card {
                w: rng.range(200, 300),
                h: rng.pick(&[48, 56, 64, 72]),
                fill,
                radius: rng.pick(&[0, 4, 8, 12]),
                font: rng.pick(&[12, 14, 16, 20, 24]),
                weight: rng.pick(&[400, 500, 700]),
                color,
            },
            1 => Item::Pill { w: rng.range(100, 180), fill, font: rng.pick(&[12, 14, 16]), weight: rng.pick(&[400, 500, 700]), color },
            2 => Item::Divider,
            _ => Item::List { count: rng.range(3, 4), w: rng.range(200, 300), h: rng.pick(&[24, 32]), gap: rng.pick(&[4, 8]), fill },
        };
        items.push(item);
    }
    Screen { pad, gap, items }
}

const W: u32 = 360;
const H: u32 = 640;

fn screen_tsx(s: &Screen) -> String {
    let mut body = String::new();
    for it in &s.items {
        match it {
            Item::Card { w, h, fill, radius, font, weight, color } => body.push_str(&format!(
                "      <HStack style={{{{ width: {w}, height: {h}, backgroundColor: '{fill}', borderRadius: {radius}, paddingLeft: 12, alignItems: 'center', flexShrink: 0 }}}}>\n        <Text style={{{{ fontSize: {font}, fontWeight: '{}', color: '{color}', lineHeight: '{}px' }}}}>Hamburgefons 0123</Text>\n      </HStack>\n",
                weight_css(*weight),
                (*font as f32 * 1.4).round()
            )),
            Item::Pill { w, fill, font, weight, color } => body.push_str(&format!(
                "      <HStack style={{{{ width: {w}, height: 32, backgroundColor: '{fill}', borderRadius: 16, alignItems: 'center', justifyContent: 'center', flexShrink: 0 }}}}>\n        <Text style={{{{ fontSize: {font}, fontWeight: '{}', color: '{color}', lineHeight: '{}px' }}}}>Label</Text>\n      </HStack>\n",
                weight_css(*weight),
                (*font as f32 * 1.4).round()
            )),
            Item::Divider => body.push_str("      <Box style={{ width: '100%', height: 1, backgroundColor: '#CBD5E1', flexShrink: 0 }} />\n"),
            Item::List { count, w, h, gap, fill } => {
                body.push_str(&format!("      <VStack style={{{{ gap: {gap}, flexShrink: 0 }}}}>\n"));
                for _ in 0..*count {
                    body.push_str(&format!(
                        "        <Box style={{{{ width: {w}, height: {h}, backgroundColor: '{fill}', borderRadius: 6, flexShrink: 0 }}}} />\n"
                    ));
                }
                body.push_str("      </VStack>\n");
            }
        }
    }
    format!(
        "export default function Synthetic() {{\n  return (\n    <VStack style={{{{ width: '100%', height: {H}, padding: {}, gap: {}, alignItems: 'flex-start', backgroundColor: '#FFFFFF' }}}}>\n{body}    </VStack>\n  );\n}}\n",
        s.pad, s.gap
    )
}

fn item_height(it: &Item) -> u32 {
    match it {
        Item::Card { h, .. } => *h,
        Item::Pill { .. } => 32,
        Item::Divider => 1,
        Item::List { count, h, gap, .. } => count * h + (count - 1) * gap,
    }
}

fn render(tsx: &Path, png: &Path, w: u32, h: u32, scale: f32) -> Result<(), String> {
    let out = Command::new(runfile("tools/aether_render"))
        .arg(tsx)
        .args(["-o", png.to_str().unwrap(), "--viewport", &format!("{w}x{h}"), "--density", &scale.to_string(), "--no-audit"])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)));
    }
    Ok(())
}

fn tokens_json() -> String {
    let mut colors: Vec<String> = PALETTE.iter().map(|(n, h)| format!("\"{n}\": {{\"$type\": \"color\", \"$value\": \"{h}\"}}")).collect();
    for (n, h) in TEXT_ON_LIGHT {
        colors.push(format!("\"{n}\": {{\"$type\": \"color\", \"$value\": \"{h}\"}}"));
    }
    colors.push(format!("\"text-inverse\": {{\"$type\": \"color\", \"$value\": \"{TEXT_ON_DARK}\"}}"));
    colors.push("\"canvas\": {\"$type\": \"color\", \"$value\": \"#FFFFFF\"}".into());
    colors.push("\"divider\": {\"$type\": \"color\", \"$value\": \"#CBD5E1\"}".into());
    format!(
        "{{\"color\": {{{}}}, \"space\": {{\"2\": {{\"$type\": \"dimension\", \"$value\": \"8px\"}}, \"3\": {{\"$type\": \"dimension\", \"$value\": \"12px\"}}, \"4\": {{\"$type\": \"dimension\", \"$value\": \"16px\"}}}}}}",
        colors.join(", ")
    )
}

fn flat(root: &Node) -> Vec<&Node> {
    let mut v = Vec::new();
    root.walk(&mut |n, _| v.push(n));
    v
}

fn iou(a: [f32; 4], b: [f32; 4]) -> f32 {
    let ix = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
    let iy = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
    if ix <= 0.0 || iy <= 0.0 {
        return 0.0;
    }
    ix * iy / (a[2] * a[3] + b[2] * b[3] - ix * iy)
}

#[derive(Default)]
struct Score {
    n: usize,
    ok: usize,
}
impl Score {
    fn add(&mut self, ok: bool) {
        self.n += 1;
        self.ok += ok as usize;
    }
    fn rate(&self) -> f32 {
        if self.n == 0 { 1.0 } else { self.ok as f32 / self.n as f32 }
    }
}

fn p90(v: &mut [f32]) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f32::total_cmp);
    v[((v.len() as f32 * 0.9).ceil() as usize).saturating_sub(1).min(v.len() - 1)]
}

#[test]
fn synthetic_ground_truth_metrics() {
    let dir = tmp("synthetic");
    let tokens = dir.join("tokens.json");
    std::fs::write(&tokens, tokens_json()).unwrap();
    let mut rng = Lcg(0x5eed_1234);
    let mut weight_all = Score::default();
    let (mut scale_ok, mut fill_ok, mut weight_ok, mut text_color_ok, mut axis_ok, mut repeat_ok, mut token_ok) =
        (Score::default(), Score::default(), Score::default(), Score::default(), Score::default(), Score::default(), Score::default());
    let (mut ious, mut radius_err, mut font_err, mut pad_err, mut gap_err, mut runtimes) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for idx in 0..10 {
        let screen = gen_screen(&mut rng);
        let tsx = dir.join(format!("s{idx}.tsx"));
        std::fs::write(&tsx, screen_tsx(&screen)).unwrap();
        for scale in [1.0_f32, 2.0, 3.0] {
            let png = dir.join(format!("s{idx}_{scale}.png"));
            render(&tsx, &png, W, H, scale).unwrap_or_else(|e| panic!("render s{idx}: {e}\n{}", screen_tsx(&screen)));
            let inputs = InspectInputs { frame: png.clone(), tokens: Some(tokens.clone()), ..Default::default() };
            let result = inspect(&inputs, &InspectOptions::default()).expect("inspect");
            let ir = &result.ir;
            runtimes.push(ir.perf.ms as f32);
            scale_ok.add((ir.frame.scale - scale).abs() < 0.01);
            if (ir.frame.scale - scale).abs() >= 0.01 {
                continue;
            }
            let nodes = flat(&ir.root);
            // Root stack: vertical with known padding/gap.
            let root_axis = ir.root.layout.as_ref().map(|l| l.axis.as_str()).unwrap_or("");
            axis_ok.add(root_axis == "vertical");
            if let Some(l) = &ir.root.layout {
                pad_err.push((l.padding_dp[0] - screen.pad as f32).abs());
                pad_err.push((l.padding_dp[3] - screen.pad as f32).abs());
                if let Some(g) = l.gap_dp {
                    gap_err.push((g - screen.gap as f32).abs());
                }
            }
            let mut y = screen.pad as f32;
            for it in &screen.items {
                let h = item_height(it) as f32;
                match it {
                    Item::Card { w, fill, font, weight, color, .. } | Item::Pill { w, fill, font, weight, color, .. } => {
                        let radius = match it { Item::Card { radius, .. } => *radius as f32, _ => 16.0 };
                        let expect = [screen.pad as f32, y, *w as f32, h];
                        let best = nodes.iter().filter(|n| n.kind == "surface").max_by(|a, b| iou(a.bounds_dp, expect).total_cmp(&iou(b.bounds_dp, expect)));
                        let Some(s) = best else { ious.push(0.0); continue };
                        ious.push(iou(s.bounds_dp, expect));
                        let f = s.fill.as_ref().map(|f| f.hex.clone()).unwrap_or_default();
                        fill_ok.add(f.eq_ignore_ascii_case(fill));
                        token_ok.add(s.fill.as_ref().and_then(|f| f.token.clone()).is_some_and(|t| PALETTE.iter().any(|(n, h)| h.eq_ignore_ascii_case(fill) && t == format!("color-{n}"))));
                        let measured_r = s.radius_dp.unwrap_or(0.0).min(h / 2.0);
                        radius_err.push((measured_r - radius.min(h / 2.0)).abs());
                        let text = flat(s).into_iter().find(|n| n.kind == "text");
                        let tl = ir.detections.text_lines.iter().find(|l| text.is_some_and(|t| t.bounds_dp == l.bounds_dp));
                        if let Some(l) = tl {
                            println!("WEIGHT s{idx}@{scale}x font {font} weight {weight} ratio {:.3} cap {}", l.stroke_ratio, l.cap_height_dp);
                        }
                        if let Some(t) = text.and_then(|t| t.text.as_ref()) {
                            if (t.font_size_dp - *font as f32).abs() > 1.0 || t.font_weight != *weight || !t.color_hex.eq_ignore_ascii_case(color) {
                                println!(
                                    "TEXT MISS s{idx}@{scale}x: expected {font}sp/{weight} {color} got {}sp/{} {} (glyphs {})",
                                    t.font_size_dp, t.font_weight, t.color_hex, t.glyphs
                                );
                            }
                            font_err.push((t.font_size_dp - *font as f32).abs());
                            weight_all.add(t.font_weight == *weight);
                            if t.weight_confidence >= 0.8 {
                                weight_ok.add(t.font_weight == *weight);
                            }
                            text_color_ok.add(t.color_hex.eq_ignore_ascii_case(color));
                        } else {
                            println!("TEXT MISSING s{idx}@{scale}x in {:?}", s.bounds_dp);
                            font_err.push(99.0);
                            weight_all.add(false);
                            text_color_ok.add(false);
                        }
                    }
                    Item::List { count, .. } => {
                        let found = nodes.iter().any(|n| n.repeat.as_ref().is_some_and(|r| r.count == *count as usize));
                        if !found {
                            let outline: Vec<String> = nodes.iter().map(|n| format!("{}:{}:{:?}", n.id, n.kind, n.bounds_dp)).collect();
                            println!("REPEAT MISS s{idx}@{scale}x count {count} at y={y}: {}", outline.join(" "));
                        }
                        repeat_ok.add(found);
                    }
                    Item::Divider => {}
                }
                y += h + screen.gap as f32;
            }
            if idx < 3 && scale == 2.0 {
                check_overlay(&dir, idx, &result);
            }
        }
    }
    ious.sort_by(f32::total_cmp);
    let median_iou = ious.get(ious.len() / 2).copied().unwrap_or(0.0);
    let (r90, f90, pad90, gap90, rt90) = (p90(&mut radius_err), p90(&mut font_err), p90(&mut pad_err), p90(&mut gap_err), p90(&mut runtimes));
    let report = format!(
        "scale={:.3} iou_median={:.3} fill={:.3} radius_p90={:.2} font_p90={:.2} weight_confident={:.3} weight_all={:.3} text_color={:.3} axis={:.3} pad_p90={:.2} gap_p90={:.2} repeat={:.3} token={:.3} runtime_p90_ms={:.0}",
        scale_ok.rate(), median_iou, fill_ok.rate(), r90, f90, weight_ok.rate(), weight_all.rate(), text_color_ok.rate(), axis_ok.rate(), pad90, gap90, repeat_ok.rate(), token_ok.rate(), rt90
    );
    println!("SYNTHETIC METRICS: {report}");
    if let Ok(out) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        let _ = std::fs::write(Path::new(&out).join("synthetic_metrics.txt"), &report);
    }
    assert!(scale_ok.rate() >= 0.98, "{report}");
    assert!(median_iou >= 0.95, "{report}");
    assert!(fill_ok.rate() >= 0.95, "{report}");
    assert!(r90 <= 1.0, "{report}");
    assert!(f90 <= 1.0, "{report}");
    assert!(weight_ok.rate() >= 0.85, "{report}");
    assert!(axis_ok.rate() >= 0.9, "{report}");
    assert!(pad90 <= 2.0 && gap90 <= 2.0, "{report}");
    assert!(repeat_ok.rate() >= 0.9, "{report}");
    assert!(token_ok.rate() >= 0.95, "{report}");
}

fn check_overlay(dir: &Path, idx: usize, result: &aether_mock_inspect::Inspection) {
    let out_dir = dir.join(format!("out{idx}"));
    std::fs::create_dir_all(&out_dir).unwrap();
    let files = emit_overlay::write_overlays(&out_dir, "frame", &result.frame.rgba, &result.ir, &[]).expect("overlay");
    assert!(files.files.iter().any(|f| f.ends_with("frame.annotated.png")));
    assert!(out_dir.join("ids.json").is_file());
}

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

//! `aether fit`: tunes a component's numeric style values against goldens.
//!
//! The author writes structure and behaviour; this searches the numbers. Every
//! numeric style literal -- font sizes, line heights, padding, margins, gaps,
//! insets, widths, heights, corner radii -- is a parameter (see [`params`]).
//! The caller supplies the scorer (render the candidate source, compare it
//! with the goldens, return a similarity percentage), so the same search
//! serves the eval harness, the `aether_fit` CLI and watch mode.
//!
//! The search is a greedy coordinate descent:
//! - identical values move together first (every `fontSize: 18`), then single values; typography
//!   before spacing before sizes;
//! - a `fontSize` may also snap to a calibrated type style's size;
//! - no value moves further than a per-property cap from what was authored, so it corrects
//!   measurements rather than redesigning;
//! - it stops once the score clears the target by a margin (going further overfits to pixels),
//!   after a full pass that finds nothing, or at its render and time budget.
//!
//! Structure, text, colours and logic are never touched: a draft whose layout
//! is wrong plateaus below the target, and the result says so.

pub mod native;
pub mod params;
pub mod pixel;

use std::collections::HashMap;
use std::time::{Duration, Instant};

pub use params::{
    find_params, find_params_dart, find_params_kt, find_params_swift, format_number,
    is_dart_source, is_kotlin_source, is_swift_source, rewrite, Kind, Param,
};

/// How far and how long to search.
#[derive(Clone, Debug)]
pub struct FitOptions {
    /// The similarity to reach, in percent.
    pub target: f64,
    /// How far past `target` to keep going before stopping.
    pub margin: f64,
    /// The most candidate renders (cached repeats are free).
    pub max_renders: usize,
    /// The wall-time limit.
    pub max_time: Duration,
    /// Calibrated type-style font sizes a `fontSize` may snap to.
    pub snap_font_sizes: Vec<f64>,
    /// The smallest improvement that counts as a better candidate.
    pub min_gain: f64,
    /// The score of the unmodified source, if the caller already has it.
    pub start_score: Option<f64>,
    /// Keep font sizes on whole points (or a calibrated `snap_font_sizes` value): no `13.5`
    /// sizes tuned to the fast preview's glyph widths. For standalone code scored by Aether's
    /// renderer, whose text metrics only approximate SF Pro / Roboto.
    pub integer_font_sizes: bool,
}

impl Default for FitOptions {
    fn default() -> Self {
        Self {
            target: 92.0,
            margin: 1.5,
            max_renders: 120,
            max_time: Duration::from_secs(20),
            snap_font_sizes: Vec::new(),
            min_gain: 0.05,
            start_score: None,
            integer_font_sizes: false,
        }
    }
}

/// One literal the fit changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// 1-based source line.
    pub line: usize,
    /// The style property.
    pub key: String,
    /// The authored value.
    pub old: f64,
    /// The fitted value.
    pub new: f64,
}

/// Why the search stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The score cleared `target + margin` (or already did).
    Reached,
    /// A full pass found no better value.
    Plateaued,
    /// The render or time budget ran out.
    Budget,
}

/// The outcome of a fit.
#[derive(Clone, Debug)]
pub struct FitResult {
    /// The fitted source (identical to the input when nothing changed).
    pub source: String,
    /// Score of the input.
    pub start: f64,
    /// Score of `source`.
    pub best: f64,
    /// The literals that changed, in source order.
    pub changes: Vec<Change>,
    /// Candidate renders used (excluding the start score if supplied).
    pub renders: usize,
    /// Wall time spent.
    pub elapsed: Duration,
    /// How many numeric style literals were considered.
    pub considered: usize,
    /// Why the search stopped.
    pub stop: Stop,
}

impl FitResult {
    /// One `file:line: key old -> new` line per change.
    pub fn change_lines(&self, file: &str) -> Vec<String> {
        self.changes
            .iter()
            .map(|c| {
                format!(
                    "{file}:{}: {} {} -> {}",
                    c.line,
                    c.key,
                    format_number(c.old),
                    format_number(c.new)
                )
            })
            .collect()
    }

    /// Like [`FitResult::change_lines`], but identical moves share a line:
    /// `file:25,61,88: fontSize 12 -> 11.5`.
    pub fn grouped_change_lines(&self, file: &str) -> Vec<String> {
        let mut groups: Vec<(&Change, Vec<usize>)> = Vec::new();
        for c in &self.changes {
            match groups
                .iter_mut()
                .find(|(g, _)| g.key == c.key && g.old == c.old && g.new == c.new)
            {
                Some((_, lines)) => lines.push(c.line),
                None => groups.push((c, vec![c.line])),
            }
        }
        groups
            .into_iter()
            .map(|(c, lines)| {
                let lines: Vec<String> = lines.iter().map(usize::to_string).collect();
                format!(
                    "{file}:{}: {} {} -> {}",
                    lines.join(","),
                    c.key,
                    format_number(c.old),
                    format_number(c.new)
                )
            })
            .collect()
    }
}

/// Why a fit could not run.
#[derive(Clone, Debug, PartialEq)]
pub enum FitError {
    /// The source does not parse.
    Parse(String),
    /// The scorer could not score the unmodified source (it fails to compile
    /// or render).
    Unscorable,
}

impl std::fmt::Display for FitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FitError::Parse(e) => write!(f, "{e}"),
            FitError::Unscorable => write!(f, "the component does not compile or render"),
        }
    }
}

impl std::error::Error for FitError {}

/// Font sizes of the measured type styles in an `aether inspect`
/// `CALIBRATION.md` (lines like `` - `TS1`: `fontSize: 16`, ... ``).
pub fn calibrated_font_sizes(calibration_md: &str) -> Vec<f64> {
    let mut sizes: Vec<f64> = calibration_md
        .lines()
        .filter(|l| l.trim_start().starts_with("- `TS"))
        .filter_map(|l| {
            let rest = &l[l.find("`fontSize: ")? + "`fontSize: ".len()..];
            rest[..rest.find('`')?].trim().parse::<f64>().ok()
        })
        .collect();
    sizes.sort_by(|a, b| a.total_cmp(b));
    sizes.dedup();
    sizes
}

/// Tunes `src`'s numeric style literals to maximise `scorer`.
///
/// `scorer` renders a candidate source and returns its similarity in percent,
/// or `None` if the candidate fails to compile or render (such candidates are
/// skipped).
pub fn fit(
    src: &str,
    scorer: &mut dyn FnMut(&str) -> Option<f64>,
    opts: &FitOptions,
) -> Result<FitResult, FitError> {
    let began = Instant::now();
    let params = find_params(src).map_err(FitError::Parse)?;
    let mut search = Search { scorer, cache: HashMap::new(), renders: 0 };
    let start = match opts.start_score {
        Some(s) => s,
        None => search.score(src).ok_or(FitError::Unscorable)?,
    };
    search.cache.insert(src.to_string(), Some(start));

    let mut values: Vec<f64> = params.iter().map(|p| p.value).collect();
    let mut best = start;
    let goal = opts.target + opts.margin;
    let out_of_budget =
        |renders: usize| renders >= opts.max_renders || began.elapsed() >= opts.max_time;

    let moves = move_order(&params);
    let mut stop = Stop::Reached;
    if best < goal {
        stop = Stop::Plateaued;
        let mut improved = true;
        'passes: while improved {
            improved = false;
            for group in &moves {
                if best >= goal {
                    stop = Stop::Reached;
                    break 'passes;
                }
                if out_of_budget(search.renders) {
                    stop = Stop::Budget;
                    break 'passes;
                }
                let lead = &params[group[0]];
                let mut deltas: Vec<f64> = lead.kind.deltas().to_vec();
                if lead.kind == Kind::FontSize {
                    let current = values[group[0]];
                    if opts.integer_font_sizes {
                        // Whole-point targets only: `14.5 -> 14 / 15`, `14 -> 13 / 15 / 12 / 16`.
                        deltas.retain(|d| ((current + d) - (current + d).round()).abs() < 1e-9);
                        for target in [current.floor(), current.ceil()] {
                            let d = target - current;
                            if d.abs() > 1e-9 {
                                deltas.push(d);
                            }
                        }
                    }
                    deltas.extend(
                        opts.snap_font_sizes
                            .iter()
                            .map(|s| s - current)
                            .filter(|d| d.abs() <= 3.0 && d.abs() > 1e-9),
                    );
                }
                deltas.sort_by(|a, b| a.abs().total_cmp(&b.abs()).then(a.total_cmp(b)));
                deltas.dedup_by(|a, b| (*a - *b).abs() < 1e-9);

                let mut chosen: Option<(f64, f64)> = None;
                for d in deltas {
                    let Some(cand) = shifted(&params, &values, group, d) else {
                        continue;
                    };
                    let sim = search.score(&rewrite(src, &params, &cand));
                    let bar = chosen.map_or(best, |(_, s)| s) + opts.min_gain;
                    if let Some(sim) = sim.filter(|s| *s > bar) {
                        chosen = Some((d, sim));
                    }
                    if out_of_budget(search.renders) {
                        break;
                    }
                }
                if let Some((d, sim)) = chosen {
                    for &i in group {
                        values[i] += d;
                    }
                    best = sim;
                    improved = true;
                }
            }
            if best >= goal {
                stop = Stop::Reached;
            }
        }
    }

    let changes = params
        .iter()
        .zip(&values)
        .filter(|(p, v)| (p.value - **v).abs() > 1e-9)
        .map(|(p, v)| Change { line: p.line, key: p.key.clone(), old: p.value, new: *v })
        .collect();
    Ok(FitResult {
        source: rewrite(src, &params, &values),
        start,
        best,
        changes,
        renders: search.renders,
        elapsed: began.elapsed(),
        considered: params.len(),
        stop,
    })
}

/// A two-speed fit ([`fit_hybrid`]): a coarse pass scored by Aether's fast renderer, then a
/// fine pass scored by the native renderer.
#[derive(Clone, Debug)]
pub struct HybridFit {
    /// The coarse pass, when one ran.
    pub coarse: Option<FitResult>,
    /// The fine pass, from the coarse result.
    pub fine: FitResult,
    /// Both passes as one result against the input: `start` is the fine scorer's score of the
    /// input, `best` its score of the final source, `changes` every literal that moved.
    pub combined: FitResult,
}

/// Fits `src` in two passes: `coarse` (Aether's renderer, ~1 ms a candidate) gets close, then
/// `fine` (a native renderer, ~0.1–1 s a candidate) polishes typography and control metrics with
/// a small budget. With no `coarse` pass this is [`fit`] with `fine`, plus the combined report.
pub fn fit_hybrid(
    src: &str,
    coarse: Option<(&mut dyn FnMut(&str) -> Option<f64>, &FitOptions)>,
    fine: &mut dyn FnMut(&str) -> Option<f64>,
    fine_opts: &FitOptions,
) -> Result<HybridFit, FitError> {
    let began = Instant::now();
    let native_start = fine(src).ok_or(FitError::Unscorable)?;
    let coarse_result = match coarse {
        Some((scorer, opts)) => Some(fit(src, scorer, opts)?),
        None => None,
    };
    let mid = coarse_result.as_ref().map_or(src, |r| r.source.as_str());
    let mut opts = fine_opts.clone();
    opts.start_score = Some(if coarse_result.as_ref().is_some_and(|r| r.source != src) {
        fine(mid).ok_or(FitError::Unscorable)?
    } else {
        native_start
    });
    let fine_result = fit(mid, fine, &opts)?;
    let params_before = find_params(src).map_err(FitError::Parse)?;
    let params_after = find_params(&fine_result.source).map_err(FitError::Parse)?;
    let changes = if params_before.len() == params_after.len() {
        params_before
            .iter()
            .zip(&params_after)
            .filter(|(a, b)| (a.value - b.value).abs() > 1e-9)
            .map(|(a, b)| Change { line: a.line, key: a.key.clone(), old: a.value, new: b.value })
            .collect()
    } else {
        coarse_result
            .iter()
            .flat_map(|r| r.changes.iter().cloned())
            .chain(fine_result.changes.iter().cloned())
            .collect()
    };
    let combined = FitResult {
        source: fine_result.source.clone(),
        start: native_start,
        best: fine_result.best,
        changes,
        renders: coarse_result.as_ref().map_or(0, |r| r.renders) + fine_result.renders + 1,
        elapsed: began.elapsed(),
        considered: params_before.len(),
        stop: fine_result.stop,
    };
    Ok(HybridFit { coarse: coarse_result, fine: fine_result, combined })
}

struct Search<'f> {
    scorer: &'f mut dyn FnMut(&str) -> Option<f64>,
    cache: HashMap<String, Option<f64>>,
    renders: usize,
}

impl Search<'_> {
    fn score(&mut self, candidate: &str) -> Option<f64> {
        if let Some(s) = self.cache.get(candidate) {
            return *s;
        }
        let s = (self.scorer)(candidate);
        self.renders += 1;
        self.cache.insert(candidate.to_string(), s);
        s
    }
}

/// Moves to try: groups of identical values (same property and value) first,
/// then each literal alone; within each, by property priority, then the most
/// shared values, then source order.
fn move_order(params: &[Param]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (i, p) in params.iter().enumerate() {
        match groups.iter_mut().find(|g| {
            let q = &params[g[0]];
            q.key == p.key && (q.value - p.value).abs() < 1e-9
        }) {
            Some(g) => g.push(i),
            None => groups.push(vec![i]),
        }
    }
    let order = |g: &Vec<usize>| (params[g[0]].kind.priority(), usize::MAX - g.len(), g[0]);
    let mut shared: Vec<Vec<usize>> = groups.into_iter().filter(|g| g.len() > 1).collect();
    shared.sort_by_key(order);
    let mut singles: Vec<Vec<usize>> = (0..params.len()).map(|i| vec![i]).collect();
    singles.sort_by_key(order);
    shared.extend(singles);
    shared
}

/// `values` with every literal in `group` moved by `d`, or `None` if that
/// breaks a cap or flips a value's sign.
fn shifted(params: &[Param], values: &[f64], group: &[usize], d: f64) -> Option<Vec<f64>> {
    let mut cand = values.to_vec();
    for &i in group {
        let p = &params[i];
        let v = values[i] + d;
        if (p.value >= 0.0 && v < 0.0) || (v - p.value).abs() > p.kind.cap(p.value) + 1e-9 {
            return None;
        }
        match p.kind {
            Kind::TailwindSpacing | Kind::TailwindSize => {
                if v > 96.0 || (v - v.round()).abs() > 1e-9 {
                    return None;
                }
            }
            Kind::TailwindRadius => {
                if params::tailwind_radius_class(v).is_none() {
                    return None;
                }
            }
            _ => {}
        }
        cand[i] = v;
    }
    Some(cand)
}

/// Host:port of the live `kotlin_daemon` (`AETHER_KOTLIN_DAEMON_URL`, or
/// `127.0.0.1:9090`).
pub fn kotlin_daemon_addr() -> String {
    let raw = std::env::var("AETHER_KOTLIN_DAEMON_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "127.0.0.1:9090".to_string());
    let without_scheme = raw
        .trim()
        .strip_prefix("http://")
        .or_else(|| raw.trim().strip_prefix("https://"))
        .unwrap_or(raw.trim());
    without_scheme.split('/').next().unwrap_or("127.0.0.1:9090").to_string()
}

/// Compiles an Aether Kotlin (`.kt`) source string to `UIScreen` protobuf
/// bytes in-process via `aether_compose_compiler` using the requested profile
/// (`"parity"`, `"strict"`, or `"permissive"`).
pub fn compile_kotlin_with_profile(
    src: &str,
    layout_path: &str,
    profile_name: &str,
) -> Result<Vec<u8>, String> {
    use aether_compose_compiler::diag::{ComposeCompilerProfile, ComposeDiagnosticSink};
    use aether_compose_compiler::{compile_compose_str, ComposeCompileOptions};
    use std::path::Path;

    let profile = match profile_name {
        "permissive" => ComposeCompilerProfile::Permissive,
        "parity" => ComposeCompilerProfile::Parity,
        _ => ComposeCompilerProfile::Strict,
    };
    let path = Path::new(layout_path);
    let resolve_dir =
        path.parent().filter(|p| !p.as_os_str().is_empty() && p.exists()).map(Path::to_path_buf);
    let opts =
        ComposeCompileOptions { profile, scripting: true, resolve_dir, ..Default::default() };
    let mut sink = ComposeDiagnosticSink::new();
    match compile_compose_str(src, path, &opts, &mut sink) {
        Ok(bytes) => Ok(bytes),
        Err(err) => {
            let text = sink.to_text();
            if !text.trim().is_empty() {
                Err(text.trim().to_string())
            } else {
                Err(err.to_string())
            }
        }
    }
}

/// Compiles an Aether Kotlin (`.kt`) source string to `UIScreen` protobuf
/// bytes in-process via `aether_compose_compiler`.
pub fn compile_kotlin_via_daemon(src: &str, layout_path: &str) -> Result<Vec<u8>, String> {
    compile_kotlin_with_profile(src, layout_path, "strict")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = r#"
export default function EvalComponent() {
  return (
    <Box style={{ gap: 6, padding: 12 }}>
      <Text style={{ fontSize: 18, lineHeight: 24 }}>Title</Text>
      <Text style={{ fontSize: 18 }}>Subtitle</Text>
      <Box style={{ width: 100, borderRadius: 8 }} />
    </Box>
  );
}
"#;

    /// The value of the `n`th literal for `key` in `src`.
    fn value(src: &str, key: &str, n: usize) -> f64 {
        find_params(src)
            .expect("parses")
            .into_iter()
            .filter(|p| p.key == key)
            .nth(n)
            .map_or(f64::NAN, |p| p.value)
    }

    /// A synthetic score with a known optimum: fontSize 16, gap 4, width 104.
    fn synthetic(src: &str) -> Option<f64> {
        let err = (value(src, "fontSize", 0) - 16.0).abs()
            + (value(src, "fontSize", 1) - 16.0).abs()
            + (value(src, "gap", 0) - 4.0).abs()
            + (value(src, "width", 0) - 104.0).abs() / 4.0;
        Some(100.0 - 2.0 * err)
    }

    fn unbounded() -> FitOptions {
        FitOptions {
            target: 100.0,
            margin: 0.0,
            max_renders: 10_000,
            max_time: Duration::from_secs(60),
            ..Default::default()
        }
    }

    #[test]
    fn finds_the_known_optimum() {
        let mut scorer = synthetic;
        let r = fit(SRC, &mut scorer, &unbounded()).expect("fits");
        assert_eq!(value(&r.source, "fontSize", 0), 16.0);
        assert_eq!(value(&r.source, "fontSize", 1), 16.0);
        assert_eq!(value(&r.source, "gap", 0), 4.0);
        assert_eq!(value(&r.source, "width", 0), 104.0);
        assert!((r.best - 100.0).abs() < 1e-9);
        assert_eq!(r.stop, Stop::Reached);
        assert!(r.changes.iter().any(|c| c.key == "fontSize" && c.line == 5 && c.new == 16.0));
        // Nothing else moved.
        assert_eq!(value(&r.source, "padding", 0), 12.0);
        assert_eq!(value(&r.source, "lineHeight", 0), 24.0);
    }

    #[test]
    fn shared_values_move_together_first() {
        let mut calls: Vec<String> = Vec::new();
        let mut scorer = |s: &str| {
            calls.push(s.to_string());
            synthetic(s)
        };
        let r = fit(SRC, &mut scorer, &unbounded()).expect("fits");
        // The first candidate after the start moves both `fontSize: 18`s.
        assert_eq!(value(&calls[1], "fontSize", 0), value(&calls[1], "fontSize", 1));
        assert_ne!(value(&calls[1], "fontSize", 0), 18.0);
        assert!(r.renders < 60, "used {} renders", r.renders);
    }

    #[test]
    fn respects_caps() {
        // The optimum is far away; every value stays within its cap.
        let mut scorer = |s: &str| {
            Some(
                100.0 - (value(s, "fontSize", 0) - 8.0).abs() - (value(s, "width", 0) - 10.0).abs(),
            )
        };
        let r = fit(SRC, &mut scorer, &unbounded()).expect("fits");
        assert_eq!(value(&r.source, "fontSize", 0), 16.0); // 18 - cap 2
        assert_eq!(value(&r.source, "width", 0), 85.0); // 100 - 15%
        assert_eq!(r.stop, Stop::Plateaued);
    }

    #[test]
    fn stops_at_target_plus_margin() {
        let mut scorer = synthetic;
        let opts = FitOptions { target: 92.0, margin: 1.5, ..unbounded() };
        let r = fit(SRC, &mut scorer, &opts).expect("fits");
        assert!(r.best >= 93.5);
        assert!(r.best < 100.0, "kept going past the margin: {}", r.best);
        assert_eq!(r.stop, Stop::Reached);
    }

    #[test]
    fn snaps_font_sizes_to_calibrated_styles() {
        // The measured size is 15.25, off the 0.5 step grid.
        let mut scorer = |s: &str| {
            Some(
                100.0
                    - (value(s, "fontSize", 0) - 15.25).abs()
                    - (value(s, "fontSize", 1) - 15.25).abs(),
            )
        };
        let src17 = SRC.replace("fontSize: 18", "fontSize: 17");
        let stepped = fit(&src17, &mut scorer, &unbounded()).expect("fits");
        assert_ne!(value(&stepped.source, "fontSize", 0), 15.25);
        let opts = FitOptions { snap_font_sizes: vec![15.25], ..unbounded() };
        let snapped = fit(&src17, &mut scorer, &opts).expect("fits");
        assert_eq!(value(&snapped.source, "fontSize", 0), 15.25);
        // Snapping is still bounded by the font cap of 2.
        let far = fit(SRC, &mut scorer, &opts).expect("fits");
        assert_eq!(value(&far.source, "fontSize", 0), 16.0);
    }

    #[test]
    fn integer_font_sizes_never_land_on_half_points() {
        // The preview's optimum is 16.5; standalone fitting stops at a whole size.
        let mut scorer = |s: &str| Some(100.0 - (value(s, "fontSize", 0) - 16.5).abs() * 4.0);
        let free = fit(SRC, &mut scorer, &unbounded()).expect("fits");
        assert_eq!(value(&free.source, "fontSize", 0), 16.5);
        let opts = FitOptions { integer_font_sizes: true, ..unbounded() };
        let whole = fit(SRC, &mut scorer, &opts).expect("fits");
        let size = value(&whole.source, "fontSize", 0);
        assert_eq!(size.fract(), 0.0, "{size}");
        assert!(size == 16.0 || size == 17.0, "{size}");
    }

    #[test]
    fn hybrid_fit_coarse_then_fine() {
        // The coarse scorer is a proxy whose optimum is 15; the fine (native) scorer's is 16.
        let mut coarse = |s: &str| Some(100.0 - (value(s, "fontSize", 0) - 15.0).abs() * 4.0);
        let mut fine = |s: &str| Some(100.0 - (value(s, "fontSize", 0) - 16.0).abs() * 4.0);
        let src17 = SRC.replace("fontSize: 18", "fontSize: 17");
        let opts = unbounded();
        let r = fit_hybrid(&src17, Some((&mut coarse, &opts)), &mut fine, &opts).expect("fits");
        assert_eq!(value(&r.coarse.as_ref().expect("coarse").source, "fontSize", 0), 15.0);
        assert_eq!(value(&r.combined.source, "fontSize", 0), 16.0);
        assert!(r.combined.best >= r.combined.start);
        assert!(
            r.combined.changes.iter().all(|c| c.old == 17.0 && c.new == 16.0),
            "{:?}",
            r.combined.changes
        );
        let native_only = fit_hybrid(&src17, None, &mut fine, &opts).expect("fits");
        assert!(native_only.coarse.is_none());
        assert_eq!(value(&native_only.combined.source, "fontSize", 0), 16.0);
    }

    #[test]
    fn honours_the_render_budget() {
        let mut scorer = synthetic;
        let opts = FitOptions { max_renders: 5, ..unbounded() };
        let r = fit(SRC, &mut scorer, &opts).expect("fits");
        assert!(r.renders <= 5 + 1, "used {} renders", r.renders);
        assert_eq!(r.stop, Stop::Budget);
    }

    #[test]
    fn already_at_target_changes_nothing() {
        let mut scorer = |_: &str| Some(97.0);
        let r = fit(SRC, &mut scorer, &FitOptions::default()).expect("fits");
        assert_eq!(r.source, SRC);
        assert!(r.changes.is_empty());
        assert_eq!(r.renders, 1);
        assert_eq!(r.stop, Stop::Reached);
    }

    #[test]
    fn uses_a_supplied_start_score() {
        let mut scorer = |_: &str| Some(50.0);
        let opts = FitOptions { start_score: Some(95.0), ..Default::default() };
        let r = fit(SRC, &mut scorer, &opts).expect("fits");
        assert_eq!(r.renders, 0);
        assert_eq!(r.start, 95.0);
    }

    #[test]
    fn reports_unscorable_and_unparsable_sources() {
        let mut never = |_: &str| None;
        assert_eq!(fit(SRC, &mut never, &FitOptions::default()).err(), Some(FitError::Unscorable));
        let mut scorer = synthetic;
        assert!(matches!(
            fit("const x = {", &mut scorer, &FitOptions::default()),
            Err(FitError::Parse(_))
        ));
    }

    #[test]
    fn skips_candidates_that_fail_to_render() {
        let mut scorer = |s: &str| {
            if value(s, "gap", 0) < 6.0 {
                None
            } else {
                synthetic(s)
            }
        };
        let r = fit(SRC, &mut scorer, &unbounded()).expect("fits");
        assert_eq!(value(&r.source, "gap", 0), 6.0);
        assert_eq!(value(&r.source, "fontSize", 0), 16.0);
    }

    #[test]
    fn formats_change_lines() {
        let mut scorer = synthetic;
        let r = fit(SRC, &mut scorer, &unbounded()).expect("fits");
        let lines = r.change_lines("EvalComponent.tsx");
        assert!(lines.contains(&"EvalComponent.tsx:5: fontSize 18 -> 16".to_string()), "{lines:?}");
        assert!(lines.contains(&"EvalComponent.tsx:4: gap 6 -> 4".to_string()), "{lines:?}");
    }

    #[test]
    fn groups_identical_changes() {
        let mut scorer = synthetic;
        let r = fit(SRC, &mut scorer, &unbounded()).expect("fits");
        let lines = r.grouped_change_lines("A.tsx");
        assert!(lines.contains(&"A.tsx:5,6: fontSize 18 -> 16".to_string()), "{lines:?}");
        assert_eq!(lines.len(), r.changes.len() - 1);
    }

    #[test]
    fn parses_calibrated_font_sizes() {
        let md = "## Type Styles\n  - `TS1`: `fontSize: 16`, `fontWeight: 500` (title)\n  - `TS2`: `fontSize: 13.5`?, x\n  - `TS3`: `fontSize: 16`, y\nother `fontSize: 99`\n";
        assert_eq!(calibrated_font_sizes(md), vec![13.5, 16.0]);
    }
}

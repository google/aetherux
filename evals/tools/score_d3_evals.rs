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

//! Headless automated scorer for the D3-Live LLM visualization benchmark
//! (`evals/d3_live/corpus.json`).
//!
//! Evaluates each D3 v7 chart script across four deterministic gates:
//! 1. **Syntax & Budget Gate:** Clean execution in `d3_live::D3Engine` within
//!    loop/recursion/work-unit limits with zero `DL*` error diagnostics.
//! 2. **Geometry & Axis Gate:** Expected SVG element tags, minimum mark count, finite in-bounds
//!    geometry, and axis tick lines/labels when required.
//! 3. **Interactivity & Hit-Test Gate:** Expected interactive `picks` count, exact
//!    polygonal/polyline hit outlines when required, and live `click` event dispatch firing
//!    `.on('click', ...)` cleanly.
//! 4. **Behavior Gate:** selectable edges (`from`/`to`), required labels and attributes (for
//!    edits), scripted interaction simulations (`d3-live sim`: hover, click, zoom, brush, drag,
//!    time), entry animations, and visual similarity to a reference image.
//! 5. **Cross-Realm Determinism Gate:** Byte-identical `<svg>`, `CL2D`, and `AE2D` outputs across
//!    two independent `D3Engine` worker realms.
//!
//! Layout and accessibility lint (`DL4xx`, `DL6xx`) is reported per task but does not fail it.
//!
//! With `--generate`, the binary is also the LLM benchmark runner (`d3_evals/runner.rs`): it asks
//! a model for every task in a `vanilla` and/or `guided` arm, scores first tries and one optional
//! repair turn, judges renders with a VLM, and reports missing D3 symbols.

#[path = "d3_evals/report.rs"]
mod report;
#[path = "d3_evals/runner.rs"]
mod runner;
#[path = "d3_evals/symbols.rs"]
mod symbols;

use ::d3_live::{D3Engine, D3SceneNode, EngineOptions, InputEvent, RunRequest, Severity};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex, OnceLock};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct D3Corpus {
    pub suite: String,
    pub version: String,
    pub description: String,
    pub tasks: Vec<D3EvalTask>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct D3EvalTask {
    pub id: String,
    pub family: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
    #[serde(default = "default_theme")]
    pub theme: String,
    pub prompt: String,
    pub data: serde_json::Value,
    pub expectations: D3TaskExpectations,
    pub reference_code: String,
    /// `generate` (default), `edit` (change `base_code` per `prompt`) or `image` (recreate
    /// `reference_image`).
    #[serde(default = "default_kind")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_code: Option<String>,
    /// Pick ids selected when the edit is requested.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selected_ids: Vec<String>,
    /// PNG path relative to the corpus file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_image: Option<String>,
    /// Directory of the corpus file, for `reference_image`.
    #[serde(skip)]
    pub base_dir: PathBuf,
}

impl D3EvalTask {
    pub fn reference_image_path(&self) -> Option<PathBuf> {
        self.reference_image.as_ref().map(|p| self.base_dir.join(p))
    }
}

fn default_theme() -> String {
    "light".to_string()
}

fn default_kind() -> String {
    "generate".to_string()
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct D3TaskExpectations {
    pub min_marks: usize,
    pub expected_tags: Vec<String>,
    pub require_axes: bool,
    pub min_picks: usize,
    pub require_polygonal_pick: bool,
    /// Clicking the last pick must `emit` something.
    #[serde(default = "yes")]
    pub require_click_emit: bool,
    /// Picks of kind `edge` with both endpoints.
    #[serde(default)]
    pub min_edge_picks: usize,
    /// Strings that must appear in some `<text>`.
    #[serde(default)]
    pub required_text: Vec<String>,
    #[serde(default)]
    pub required_attrs: Vec<RequiredAttr>,
    /// `d3-live sim` actions run after the first render.
    #[serde(default)]
    pub sim: Vec<Value>,
    #[serde(default)]
    pub sim_expect: Option<SimExpect>,
    /// The first frame has running transitions.
    #[serde(default)]
    pub animates: bool,
    /// Minimum `(foregroundIou + edgeIou) / 2` against `reference_image`.
    #[serde(default)]
    pub min_similarity: Option<f64>,
}

/// An attribute an element (found by its `id`) must have, optionally with one of `values`
/// (case-insensitive).
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RequiredAttr {
    pub id: String,
    pub attr: String,
    #[serde(default)]
    pub values: Vec<String>,
}

/// What a simulation must show.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct SimExpect {
    /// Some step emits this event.
    #[serde(default)]
    pub emit: Option<String>,
    /// Some step changes the chart.
    #[serde(default)]
    pub mutated: bool,
    /// Some step leaves a zoom transform with `k != 1`.
    #[serde(default)]
    pub zoomed: bool,
    /// Some step leaves a brush selection.
    #[serde(default)]
    pub brushed: bool,
    /// No transitions are running at the end.
    #[serde(default)]
    pub settles: bool,
    /// Timers are running.
    #[serde(default)]
    pub timers: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TaskScoreReport {
    pub id: String,
    pub family: String,
    pub passed: bool,
    pub syntax_ok: bool,
    pub geometry_ok: bool,
    pub interactivity_ok: bool,
    pub behavior_ok: bool,
    pub deterministic_ok: bool,
    pub mark_count: usize,
    pub pick_count: usize,
    pub edge_pick_count: usize,
    pub emitted_on_click: usize,
    pub svg_bytes: usize,
    pub cl2d_bytes: usize,
    pub ae2d_bytes: usize,
    /// `DL4xx` / `DL6xx` findings (`"DL601: ..."`); reported, not gating.
    pub lint: Vec<String>,
    /// Similarity to `reference_image`, when the task has one.
    pub similarity: Option<f64>,
    pub failures: Vec<String>,
}

impl TaskScoreReport {
    fn failed(task: &D3EvalTask, failure: String) -> Self {
        Self {
            id: task.id.clone(),
            family: task.family.clone(),
            passed: false,
            syntax_ok: false,
            geometry_ok: false,
            interactivity_ok: false,
            behavior_ok: false,
            deterministic_ok: false,
            mark_count: 0,
            pick_count: 0,
            edge_pick_count: 0,
            emitted_on_click: 0,
            svg_bytes: 0,
            cl2d_bytes: 0,
            ae2d_bytes: 0,
            lint: vec![],
            similarity: None,
            failures: vec![failure],
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct SuiteScoreSummary {
    pub suite: String,
    pub total_tasks: usize,
    pub passed_tasks: usize,
    pub pass_rate_pct: f64,
    pub reports: Vec<TaskScoreReport>,
}

struct EvalJob {
    task: D3EvalTask,
    candidate_code: String,
    reply: mpsc::Sender<TaskScoreReport>,
}

fn collect_tree_tags(node: &D3SceneNode, tags: &mut BTreeSet<String>) {
    tags.insert(node.tag.clone());
    for child in &node.children {
        collect_tree_tags(child, tags);
    }
}

fn count_axis_ticks(node: &D3SceneNode) -> (usize, usize) {
    let mut lines = 0usize;
    let mut texts = 0usize;
    fn walk(n: &D3SceneNode, in_axis_or_tick: bool, lines: &mut usize, texts: &mut usize) {
        let cls = n.attr_str("class").unwrap_or_default();
        let is_structural_tick_group = n.tag == "g"
            && n.children.iter().any(|c| c.tag == "line")
            && n.children.iter().any(|c| c.tag == "text");
        let axis_here = in_axis_or_tick
            || cls.contains("tick")
            || cls.contains("domain")
            || is_structural_tick_group;
        if axis_here {
            if n.tag == "line" || n.tag == "path" {
                *lines += 1;
            } else if n.tag == "text" {
                *texts += 1;
            }
        }
        for c in &n.children {
            walk(c, axis_here, lines, texts);
        }
    }
    walk(node, false, &mut lines, &mut texts);
    (lines, texts)
}

fn score_on_engines(
    engine_a: &mut D3Engine,
    engine_b: &mut D3Engine,
    task: &D3EvalTask,
    code: &str,
) -> TaskScoreReport {
    let mut failures = Vec::new();
    let scene_id = format!("eval_{}", task.id);
    let req = RunRequest {
        scene_id: scene_id.clone(),
        code: code.to_string(),
        data: task.data.clone(),
        state: serde_json::Value::Object(serde_json::Map::new()),
        width: task.width,
        height: task.height,
        theme: task.theme.clone(),
        seed: Some(0xD3_E7A1),
        max_nodes: 10_000,
    };

    let out_a = match engine_a.run(&req) {
        Ok(o) => o,
        Err(diag) => {
            let _ = engine_a.drop_scene(&scene_id);
            let _ = engine_b.run(&req);
            let _ = engine_b.drop_scene(&scene_id);
            return TaskScoreReport::failed(
                task,
                format!("compile error [{}]: {}", diag.code, diag.message),
            );
        }
    };

    for d in &out_a.diagnostics {
        if d.severity == Severity::Error {
            failures.push(format!("diagnostic error [{}]: {}", d.code, d.message));
        }
    }
    let syntax_ok = failures.is_empty();

    // Gate 2: Geometry, SVG tags, finite bounds, and axes.
    let mut geom_failures = Vec::new();
    let mark_count = out_a.scene.items.len();
    if mark_count < task.expectations.min_marks {
        geom_failures.push(format!(
            "mark_count {} < expected min_marks {}",
            mark_count, task.expectations.min_marks
        ));
    }
    let mut present_tags = BTreeSet::new();
    collect_tree_tags(&out_a.d3_scene.tree, &mut present_tags);
    for req_tag in &task.expectations.expected_tags {
        if !present_tags.contains(req_tag) {
            geom_failures.push(format!("missing expected SVG tag <{req_tag}>"));
        }
    }
    if task.expectations.require_axes {
        let (tick_lines, tick_texts) = count_axis_ticks(&out_a.d3_scene.tree);
        if tick_lines < 2 || tick_texts < 2 {
            geom_failures.push(format!(
                "expected axis ticks/labels, found {tick_lines} lines and {tick_texts} labels"
            ));
        }
    }
    if !out_a.svg_markup.starts_with("<svg") || !out_a.svg_markup.trim_end().ends_with("</svg>") {
        geom_failures.push("malformed root <svg> markup".to_string());
    }
    let geometry_ok = geom_failures.is_empty();
    failures.extend(geom_failures);

    // Gate 3: Interactivity, polygonal hit regions, and live click dispatch.
    let mut inter_failures = Vec::new();
    let pick_count = out_a.d3_scene.picks.len();
    if pick_count < task.expectations.min_picks {
        inter_failures.push(format!(
            "pick_count {} < expected min_picks {}",
            pick_count, task.expectations.min_picks
        ));
    }
    for (idx, p) in out_a.d3_scene.picks.iter().enumerate() {
        if !p.x.is_finite() || !p.y.is_finite() || !p.width.is_finite() || !p.height.is_finite() {
            inter_failures.push(format!("pick[{idx}] has non-finite bounding box"));
        }
    }
    if task.expectations.require_polygonal_pick {
        let has_poly =
            out_a.d3_scene.picks.iter().any(|p| p.polygon.len() >= 8 || p.stroke_slop > 0.0);
        if !has_poly {
            inter_failures.push(
                "expected at least one polygonal/polyline pick outline (`polygon.len() >= 8`)"
                    .to_string(),
            );
        }
    }

    let mut emitted_on_click = 0usize;
    // Click the last mark that listens for clicks (legends and labels can be picks too).
    let picks = &out_a.d3_scene.picks;
    let click_target =
        picks.iter().rev().find(|p| p.events.iter().any(|e| e == "click")).or(picks.last());
    if let Some(first_pick) = click_target {
        let mut click_ev = InputEvent::click(
            first_pick.x + first_pick.width * 0.5,
            first_pick.y + first_pick.height * 0.5,
        );
        click_ev.target_id = Some(first_pick.node_id.clone());
        match engine_a.dispatch(&scene_id, &click_ev) {
            Ok(patch) => {
                emitted_on_click = patch.emitted.len();
            }
            Err(d) => {
                inter_failures.push(format!("click dispatch failed [{}]: {}", d.code, d.message));
            }
        }
    }
    if task.expectations.require_click_emit && emitted_on_click == 0 {
        inter_failures.push("clicking a mark emitted no event".to_string());
    }
    let _ = engine_a.drop_scene(&scene_id);
    let interactivity_ok = inter_failures.is_empty();
    failures.extend(inter_failures);

    // Gate 4: edges, required labels/attributes, simulated behavior, animation, similarity.
    let mut beh_failures = Vec::new();
    let exp = &task.expectations;
    let edge_pick_count = out_a
        .d3_scene
        .picks
        .iter()
        .filter(|p| {
            p.kind == "edge"
                && p.from.as_deref().is_some_and(|s| !s.is_empty())
                && p.to.as_deref().is_some_and(|s| !s.is_empty())
        })
        .count();
    if edge_pick_count < exp.min_edge_picks {
        beh_failures.push(format!(
            "edge picks with from/to {edge_pick_count} < expected {}",
            exp.min_edge_picks
        ));
    }
    let mut texts = Vec::new();
    collect_texts(&out_a.d3_scene.tree, &mut texts);
    for want in &exp.required_text {
        let want_lc = want.to_lowercase();
        if !texts.iter().any(|t| t.to_lowercase().contains(&want_lc)) {
            beh_failures.push(format!("missing label text {want:?}"));
        }
    }
    for ra in &exp.required_attrs {
        match find_by_id(&out_a.d3_scene.tree, &ra.id) {
            None => beh_failures.push(format!("no element with id {:?}", ra.id)),
            Some(n) => match n.attr_str(&ra.attr) {
                None => beh_failures.push(format!("#{} has no `{}`", ra.id, ra.attr)),
                Some(v)
                    if !ra.values.is_empty()
                        && !ra.values.iter().any(|w| w.eq_ignore_ascii_case(v.trim())) =>
                {
                    beh_failures.push(format!(
                        "#{} `{}` is {v:?}, expected one of {:?}",
                        ra.id, ra.attr, ra.values
                    ));
                }
                Some(_) => {}
            },
        }
    }
    if exp.animates && out_a.d3_scene.tweens.is_empty() {
        beh_failures.push("expected running transitions on the first frame".to_string());
    }
    if !exp.sim.is_empty() {
        match d3_live_cli::sim::simulate(engine_a, &req, &exp.sim) {
            Err(d) => beh_failures.push(format!("sim failed [{}]: {}", d.code, d.message)),
            Ok(sim) => beh_failures.extend(check_sim(&sim.trace, exp.sim_expect.as_ref())),
        }
    }
    let mut similarity = None;
    if let (Some(min), Some(path)) = (exp.min_similarity, task.reference_image_path()) {
        match d3_live_cli::compare::compare(
            &out_a.svg_markup,
            &path.to_string_lossy(),
            task.width,
            task.height,
        ) {
            Ok(c) => {
                let score = (c.foreground_iou + c.edge_iou) / 2.0;
                similarity = Some((score * 1000.0).round() / 1000.0);
                if score < min {
                    beh_failures.push(format!("similarity {score:.3} < {min}"));
                }
            }
            Err(e) => beh_failures.push(format!("reference compare failed: {e}")),
        }
    }
    let behavior_ok = beh_failures.is_empty();
    failures.extend(beh_failures);
    let lint: Vec<String> = out_a
        .lint(&task.data, &task.theme)
        .iter()
        .map(|d| format!("{}: {}", d.code, d.message))
        .collect();

    // Gate 4: Cross-realm byte determinism (<svg>, CL2D, AE2D).
    let cl2d_a = out_a.cl2d();
    let ae2d_a = out_a.ae2d();
    let mut det_failures = Vec::new();
    match engine_b.run(&req) {
        Ok(out_b) => {
            if out_b.svg_markup != out_a.svg_markup {
                det_failures.push("SVG output differed across independent D3Engine realms".into());
            }
            if out_b.cl2d() != cl2d_a {
                det_failures.push("CL2D bytes differed across independent D3Engine realms".into());
            }
            if out_b.ae2d() != ae2d_a {
                det_failures.push("AE2D bytes differed across independent D3Engine realms".into());
            }
            let _ = engine_b.drop_scene(&scene_id);
        }
        Err(d) => {
            det_failures.push(format!("second-realm run failed [{}]: {}", d.code, d.message));
        }
    }
    let deterministic_ok = det_failures.is_empty();
    failures.extend(det_failures);

    let passed = syntax_ok && geometry_ok && interactivity_ok && behavior_ok && deterministic_ok;
    TaskScoreReport {
        id: task.id.clone(),
        family: task.family.clone(),
        passed,
        syntax_ok,
        geometry_ok,
        interactivity_ok,
        behavior_ok,
        deterministic_ok,
        mark_count,
        pick_count,
        edge_pick_count,
        emitted_on_click,
        svg_bytes: out_a.svg_markup.len(),
        cl2d_bytes: cl2d_a.len(),
        ae2d_bytes: ae2d_a.len(),
        lint,
        similarity,
        failures,
    }
}

fn collect_texts(node: &D3SceneNode, out: &mut Vec<String>) {
    if let Some(t) = &node.text {
        out.push(t.clone());
    }
    for c in &node.children {
        collect_texts(c, out);
    }
}

fn find_by_id<'a>(node: &'a D3SceneNode, id: &str) -> Option<&'a D3SceneNode> {
    if node.id == id || node.attr_str("id").as_deref() == Some(id) {
        return Some(node);
    }
    node.children.iter().find_map(|c| find_by_id(c, id))
}

/// Failures of a `d3-live sim` trace against `expect`.
fn check_sim(trace: &Value, expect: Option<&SimExpect>) -> Vec<String> {
    let mut out = Vec::new();
    if trace["ok"] != Value::Bool(true) {
        out.push(format!("sim error: {}", trace["error"].as_str().unwrap_or("unknown")));
        return out;
    }
    let Some(e) = expect else { return out };
    let steps = trace["steps"].as_array().cloned().unwrap_or_default();
    if let Some(name) = &e.emit {
        let hit = steps.iter().any(|s| {
            s["emitted"].as_array().is_some_and(|a| a.iter().any(|x| x["name"] == name.as_str()))
        });
        if !hit {
            out.push(format!("sim: no step emitted `{name}`"));
        }
    }
    if e.mutated && !steps.iter().any(|s| s["mutated"] == Value::Bool(true)) {
        out.push("sim: no step changed the chart".to_string());
    }
    if e.zoomed
        && !steps
            .iter()
            .any(|s| s["zoomTransform"]["k"].as_f64().is_some_and(|k| (k - 1.0).abs() > 1e-6))
    {
        out.push("sim: zoom did not change the transform".to_string());
    }
    if e.brushed && !steps.iter().any(|s| !s["brushSelection"].is_null()) {
        out.push("sim: no brush selection".to_string());
    }
    if e.settles && trace["final"]["activeTweens"].as_u64().unwrap_or(0) != 0 {
        out.push("sim: transitions still running at the end".to_string());
    }
    if e.timers && trace["final"]["hasTimers"] != Value::Bool(true) {
        out.push("sim: no running timer".to_string());
    }
    out
}

/// Scores `(task, candidate_code)` on a dedicated persistent worker thread
/// owning two independent [`D3Engine`] realms.
pub fn score_task(task: &D3EvalTask, candidate_code: &str) -> TaskScoreReport {
    static WORKER: OnceLock<Mutex<mpsc::Sender<EvalJob>>> = OnceLock::new();
    let sender = WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<EvalJob>();
        std::thread::Builder::new()
            .name("d3-eval-scorer-worker".to_string())
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                let mut eng_a = D3Engine::new(EngineOptions::default()).expect("D3Engine A");
                let mut eng_b = D3Engine::new(EngineOptions::default()).expect("D3Engine B");
                while let Ok(job) = rx.recv() {
                    let report =
                        score_on_engines(&mut eng_a, &mut eng_b, &job.task, &job.candidate_code);
                    let _ = job.reply.send(report);
                }
            })
            .expect("spawn d3-eval-scorer-worker");
        Mutex::new(tx)
    });

    let (reply_tx, reply_rx) = mpsc::channel();
    sender
        .lock()
        .expect("scorer mutex")
        .send(EvalJob {
            task: task.clone(),
            candidate_code: candidate_code.to_string(),
            reply: reply_tx,
        })
        .expect("send scorer job");
    reply_rx.recv().expect("receive scorer report")
}

/// Scores an entire [`D3Corpus`], taking each task's candidate code from
/// `submissions_dir/<id>.js` when provided or `task.reference_code` otherwise.
pub fn score_corpus(corpus: &D3Corpus, submissions_dir: Option<&Path>) -> SuiteScoreSummary {
    let mut reports = Vec::with_capacity(corpus.tasks.len());
    for task in &corpus.tasks {
        let code = if let Some(dir) = submissions_dir {
            let candidate_path = dir.join(format!("{}.js", task.id));
            match std::fs::read_to_string(&candidate_path) {
                Ok(c) => c,
                Err(e) => {
                    reports.push(TaskScoreReport::failed(
                        task,
                        format!("missing submission {:?}: {e}", candidate_path),
                    ));
                    continue;
                }
            }
        } else {
            task.reference_code.clone()
        };
        reports.push(score_task(task, &code));
    }
    let total_tasks = reports.len();
    let passed_tasks = reports.iter().filter(|r| r.passed).count();
    let pass_rate_pct =
        if total_tasks == 0 { 0.0 } else { (passed_tasks as f64) * 100.0 / (total_tasks as f64) };
    SuiteScoreSummary {
        suite: corpus.suite.clone(),
        total_tasks,
        passed_tasks,
        pass_rate_pct,
        reports,
    }
}

pub fn resolve_default_corpus_path() -> PathBuf {
    let local_rel = "evals/d3_live/corpus.json";
    let mut candidates = vec![PathBuf::from(local_rel)];
    if let (Ok(srcdir), Ok(ws)) = (std::env::var("TEST_SRCDIR"), std::env::var("TEST_WORKSPACE")) {
        candidates.push(Path::new(&srcdir).join(&ws).join(local_rel));
    }
    candidates
        .into_iter()
        .find(|p| p.is_file())
        .or_else(|| runfile_by_suffix(local_rel).filter(|p| p.is_file()))
        .unwrap_or_else(|| PathBuf::from(local_rel))
}

/// The runfile for the project-relative `suffix`, wherever the project sits in the workspace:
/// under the project's runfiles directory, else the runfiles manifest entry whose path is `suffix`
/// or ends in `/{suffix}` (in the runfiles tree when that exists, else the entry's target). A
/// directory `suffix` resolves through any manifest entry under it.
fn runfile_by_suffix(suffix: &str) -> Option<PathBuf> {
    let srcdir = std::env::var_os("TEST_SRCDIR").map(PathBuf::from);
    // `file!()` is this source's path from the workspace root; less its project-relative path, it
    // locates the project in the runfiles tree.
    let project = file!().strip_suffix("evals/tools/score_d3_evals.rs").unwrap_or_default();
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

/// Reads a corpus, resolving each task's files against the corpus directory.
pub fn load_corpus(path: &Path) -> Result<D3Corpus, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("failed to read D3 corpus {}: {e}", path.display()))?;
    let mut corpus: D3Corpus = serde_json::from_str(&raw)
        .map_err(|e| format!("failed to parse D3 corpus {}: {e}", path.display()))?;
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    for t in &mut corpus.tasks {
        t.base_dir = dir.clone();
    }
    Ok(corpus)
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.iter().any(|a| a == "--generate") {
        std::process::exit(runner::main(&argv));
    }
    let mut corpus_path: Option<PathBuf> = None;
    let mut submissions_dir: Option<PathBuf> = None;
    let mut json_output = false;

    let mut args = argv.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--corpus" => corpus_path = args.next().map(PathBuf::from),
            "--submissions-dir" => submissions_dir = args.next().map(PathBuf::from),
            "--json" => json_output = true,
            _ if arg.starts_with("--corpus=") => {
                corpus_path = Some(PathBuf::from(&arg["--corpus=".len()..]));
            }
            _ if arg.starts_with("--submissions-dir=") => {
                submissions_dir = Some(PathBuf::from(&arg["--submissions-dir=".len()..]));
            }
            _ => {}
        }
    }

    let path = corpus_path.unwrap_or_else(resolve_default_corpus_path);
    let corpus = load_corpus(&path).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    });

    let summary = score_corpus(&corpus, submissions_dir.as_deref());
    if json_output {
        println!("{}", serde_json::to_string_pretty(&summary).unwrap());
    } else {
        println!(
            "D3-Live Eval Suite `{}`: {}/{} passed ({:.1}%)",
            summary.suite, summary.passed_tasks, summary.total_tasks, summary.pass_rate_pct
        );
        for r in &summary.reports {
            let badge = if r.passed { "PASS" } else { "FAIL" };
            println!(
                "  [{badge}] {:<30} ({:<11}) marks={:<3} picks={:<2} edges={:<2} svg={}B cl2d={}B ae2d={}B",
                r.id,
                r.family,
                r.mark_count,
                r.pick_count,
                r.edge_pick_count,
                r.svg_bytes,
                r.cl2d_bytes,
                r.ae2d_bytes
            );
            for f in &r.failures {
                println!("         - {f}");
            }
            for l in &r.lint {
                println!("         ~ {l}");
            }
        }
    }

    if summary.passed_tasks != summary.total_tasks {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corpus() -> D3Corpus {
        load_corpus(&resolve_default_corpus_path()).expect("corpus loads")
    }

    #[test]
    fn all_43_reference_d3_corpus_tasks_pass_every_gate_with_100_pct_score() {
        let corpus = corpus();
        assert_eq!(corpus.tasks.len(), 43, "corpus must contain 43 chart tasks");
        let kinds = |k: &str| corpus.tasks.iter().filter(|t| t.kind == k).count();
        assert_eq!((kinds("generate"), kinds("edit"), kinds("image")), (37, 3, 3));
        assert_eq!(corpus.tasks.iter().filter(|t| !t.expectations.sim.is_empty()).count(), 9);

        let summary = score_corpus(&corpus, None);
        let mut bad = Vec::new();
        for (r, t) in summary.reports.iter().zip(&corpus.tasks) {
            if !r.passed {
                bad.push(format!("{} ({}): {:?}", r.id, r.family, r.failures));
            } else if t.expectations.require_click_emit && r.emitted_on_click < 1 {
                bad.push(format!("{} ({}): click emitted 0 events", r.id, r.family));
            } else if r.cl2d_bytes <= 16 || r.ae2d_bytes <= 16 {
                bad.push(format!("{} ({}): empty binary output", r.id, r.family));
            }
        }
        assert!(bad.is_empty(), "reference tasks failed:\n{}", bad.join("\n"));
        assert_eq!(summary.passed_tasks, 43);
        assert!((summary.pass_rate_pct - 100.0).abs() < 1e-6);
    }

    #[test]
    fn new_reference_tasks_are_lint_clean() {
        let corpus = corpus();
        let summary = score_corpus(&corpus, None);
        let dirty: Vec<String> = summary.reports[20..]
            .iter()
            .filter(|r| !r.lint.is_empty())
            .map(|r| format!("{}: {:?}", r.id, r.lint))
            .collect();
        assert!(dirty.is_empty(), "{}", dirty.join("\n"));
    }

    #[test]
    fn behavior_gate_catches_missing_edges_attrs_sim_effects_and_image_drift() {
        let corpus = corpus();
        let task = |id: &str| corpus.tasks.iter().find(|t| t.id.starts_with(id)).unwrap().clone();

        // Links drawn without bound {source, target} data are not edges.
        let graph = task("d3_25");
        let no_edges =
            graph.reference_code.replace("d.source", "d.a").replace("d.target", "d.b").replace(
                ".data(links).join('line')",
                ".data(links.map(l => ({a: l.source, b: l.target}))).join('line')",
            );
        let r = score_task(&graph, &no_edges);
        assert!(r.syntax_ok && r.geometry_ok && r.interactivity_ok, "{:?}", r.failures);
        assert!(!r.behavior_ok, "{:?}", r.failures);
        assert_eq!(r.edge_pick_count, 0);

        // An edit that ignores the request fails its required attributes and labels.
        let edit = task("d3_35");
        let r = score_task(&edit, edit.base_code.as_deref().unwrap());
        assert!(!r.behavior_ok);
        assert!(r.failures.iter().any(|f| f.contains("bar_Q3")), "{:?}", r.failures);
        assert!(r.failures.iter().any(|f| f.contains("152")), "{:?}", r.failures);

        // Hover without a handler changes nothing.
        let hover = task("d3_27");
        let static_bars = hover
            .reference_code
            .split("\nsvg.selectAll('rect.bar').append('title')")
            .next()
            .unwrap();
        let r = score_task(&hover, static_bars);
        assert!(r.failures.iter().any(|f| f.contains("no step changed")), "{:?}", r.failures);

        // A bar chart is not the donut in the reference image.
        let donut = task("d3_40");
        let bars = task("d3_38");
        let r = score_task(&donut, &bars.reference_code);
        assert!(r.similarity.unwrap() < 0.45, "{:?}", r.similarity);
        assert!(!r.passed);
        assert!(score_task(&donut, &donut.reference_code).similarity.unwrap() > 0.99);
    }

    #[test]
    fn scorer_catches_syntax_error_blocked_network_empty_svg_missing_axes_and_missing_picks() {
        let corpus = corpus();
        let bar_task = &corpus.tasks[0];

        // 1. Syntax error -> syntax_ok == false.
        let r_syntax = score_task(bar_task, "const x = ;");
        assert!(!r_syntax.passed);
        assert!(!r_syntax.syntax_ok);

        // 2. Blocked network fetch `d3.csv` -> syntax_ok == false (`DL301`).
        let r_net = score_task(bar_task, "d3.csv('https://evil.example/data.csv');");
        assert!(!r_net.passed);
        assert!(!r_net.syntax_ok);
        assert!(r_net.failures.iter().any(|f| f.contains("DL301")), "{:?}", r_net.failures);

        // 3. Empty chart -> geometry_ok == false & interactivity_ok == false.
        let r_empty = score_task(bar_task, "// draws nothing");
        assert!(!r_empty.passed);
        assert!(!r_empty.geometry_ok);
        assert!(!r_empty.interactivity_ok);

        // 4. Rects without axes or `.on('click')` -> fails require_axes & min_picks.
        let r_no_axes_no_picks = score_task(
            bar_task,
            "for (let i = 0; i < 25; i++) svg.append('rect').attr('x', i * 10).attr('y', 10).attr('width', 8).attr('height', 40).attr('fill', '#2563eb');",
        );
        assert!(!r_no_axes_no_picks.passed);
        assert!(!r_no_axes_no_picks.geometry_ok);
        assert!(!r_no_axes_no_picks.interactivity_ok);
    }
}

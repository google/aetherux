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

//! The D3-Live LLM benchmark runner (`d3_eval_scorer --generate`).
//!
//! For each task and arm it asks the model for a chart, scores the first try with the
//! deterministic gates, optionally sends one repair turn with the exact failures and lint, and
//! optionally has a VLM judge score the render. Arms differ only in the system prompt:
//!
//! - `vanilla`: the bare script contract (the function's parameters), nothing about D3-Live.
//! - `guided`: D3-Live's production prompt plus the `d3-live-authoring` skill.
//!
//! Model calls go through `chart_live_ai` (Gemini, OpenAI-compatible, Anthropic, Ollama, or
//! `mock`, which replays each task's reference code for an offline end-to-end run).

use crate::report;
use crate::symbols;
use crate::{load_corpus, resolve_default_corpus_path, score_task, D3EvalTask, TaskScoreReport};
use chart_live_ai::edit::{
    describe_data, edit_messages, extract_code, extract_json_block, repair_message, Constraints,
    EditRequest, D3_SYSTEM_PROMPT,
};
use chart_live_ai::image::{first_messages, ImageRequest};
use chart_live_ai::provider::{complete, Part};
use chart_live_ai::{Dialect, Message};
use d3_live_cli::ai::{model_config, ModelConfig};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Mutex;

/// The `d3-live-authoring` skill, injected in the `guided` arm.
const SKILL: &str = include_str!(env!("D3_LIVE_SKILL_MD"));

/// The `vanilla` arm's system prompt: only what any host must say for the code to run at all.
pub const VANILLA_SYSTEM_PROMPT: &str = "You write D3 v7 code. Your code is the body of a \
function called with (d3, svg, data, state, width, height, theme, emit): d3 is D3 v7, svg is a \
d3 selection of an empty <svg> of the given width and height, data is the dataset, theme has \
colors (text, muted, axis, grid, accent, palette[10]), and emit(name, payload) sends an event to \
the host. Reply with the code in one ```js block.";

const JUDGE_SYSTEM_PROMPT: &str = "You are a strict data-visualization reviewer. Score the \
rendered chart against the request on four 1-5 scales: semantic_match (right chart type and \
intent), data_accuracy (marks match the given data and ordering), legibility_and_layout (no \
clipped or overlapping labels, readable axes and legend), aesthetics_and_contrast (polish, color \
harmony, contrast). Reply with one ```json block: {\"semantic_match\": n, \"data_accuracy\": n, \
\"legibility_and_layout\": n, \"aesthetics_and_contrast\": n, \"notes\": \"one sentence\"}.";

/// Judge rubric dimensions, in report order.
pub const JUDGE_DIMENSIONS: [&str; 4] =
    ["semantic_match", "data_accuracy", "legibility_and_layout", "aesthetics_and_contrast"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Arm {
    Vanilla,
    Guided,
}

impl Arm {
    pub fn name(self) -> &'static str {
        match self {
            Arm::Vanilla => "vanilla",
            Arm::Guided => "guided",
        }
    }

    fn system_prompt(self) -> String {
        match self {
            Arm::Vanilla => VANILLA_SYSTEM_PROMPT.to_string(),
            Arm::Guided => format!("{D3_SYSTEM_PROMPT}\n\n# D3-Live authoring guide\n\n{SKILL}"),
        }
    }
}

/// Runner options (`--generate` flags).
#[derive(Clone, Debug)]
pub struct RunOptions {
    pub corpus: PathBuf,
    pub provider: String,
    pub model: Option<String>,
    pub judge_model: Option<String>,
    pub arms: Vec<Arm>,
    pub repair: bool,
    pub render: bool,
    pub judge: bool,
    pub jobs: usize,
    pub tasks: Vec<String>,
    pub out: PathBuf,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            corpus: resolve_default_corpus_path(),
            provider: "mock".into(),
            model: None,
            judge_model: None,
            arms: vec![Arm::Vanilla, Arm::Guided],
            repair: false,
            render: false,
            judge: false,
            jobs: 4,
            tasks: vec![],
            out: std::env::temp_dir().join("d3_live_evals"),
        }
    }
}

/// One `(task, arm)` result.
#[derive(Clone, Debug, Serialize)]
pub struct Cell {
    pub task: String,
    pub family: String,
    pub kind: String,
    pub arm: Arm,
    pub first: TaskScoreReport,
    pub repaired: Option<TaskScoreReport>,
    /// The final code (after repair when there was one).
    pub code: String,
    pub first_code: String,
    pub judge: Option<Value>,
    /// Model or transport error, when the cell could not run.
    pub error: Option<String>,
    pub seconds: f64,
}

impl Cell {
    pub fn final_report(&self) -> &TaskScoreReport {
        self.repaired.as_ref().unwrap_or(&self.first)
    }
}

/// Runs `f` on a thread with a 16 MiB stack (the engine's Boa VM recurses deeply).
pub fn on_big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(f)
        .expect("spawn")
        .join()
        .expect("worker thread")
}

fn fenced(code: &str) -> String {
    format!("```js\n{}\n```", code.trim_end())
}

const MOCK_JUDGE_REPLY: &str = "```json\n{\"semantic_match\": 5, \"data_accuracy\": 5, \
\"legibility_and_layout\": 5, \"aesthetics_and_contrast\": 5, \"notes\": \"mock\"}\n```";

/// A model for one call; `mock` replays `mock_reply`.
fn model(opts: &RunOptions, judge: bool, mock_reply: &str) -> Result<ModelConfig, String> {
    let name = opts.provider.as_str();
    let m = if judge { opts.judge_model.as_deref().or(opts.model.as_deref()) } else { opts.model.as_deref() };
    let replies = if name == "mock" { vec![mock_reply.to_string()] } else { vec![] };
    let mut config = model_config(Some(name), m, replies)?;
    // Thinking models spend output tokens (and minutes) before they answer.
    config.provider.max_tokens = config.provider.max_tokens.max(32_768);
    if name != "mock" {
        config.transport = Box::new(chart_live_ai::CurlTransport { timeout_secs: 600 });
    }
    Ok(config)
}

/// `complete`, retried twice on transient server errors (HTTP 429 / 5xx).
fn complete_with_retry(m: &ModelConfig, turns: &[Message]) -> Result<String, String> {
    let mut last = String::new();
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_secs(5 * attempt));
        }
        match complete(&m.provider, turns, m.transport.as_ref()) {
            Ok(r) => return Ok(r),
            Err(e) => {
                let transient = ["HTTP 429", "HTTP 5", "\"code\": 500", "\"code\": 503", "UNAVAILABLE", "timed out"]
                    .iter()
                    .any(|k| e.contains(k));
                if !transient {
                    return Err(e);
                }
                last = e;
            }
        }
    }
    Err(last)
}

fn load_reference_image(task: &D3EvalTask) -> Result<(String, String), String> {
    let path = task.reference_image_path().ok_or("image task without reference_image")?;
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(("image/png".to_string(), d3_live_cli::encode_base64(&bytes)))
}

fn request_for(task: &D3EvalTask, code: &str) -> ::d3_live::RunRequest {
    let mut req = ::d3_live::RunRequest::new(code).with_size(task.width, task.height);
    req.data = task.data.clone();
    req.theme = task.theme.clone();
    req
}

/// The opening turns for `task` in `arm`.
fn first_turns(task: &D3EvalTask, arm: Arm) -> Result<Vec<Message>, String> {
    let system = Message::text("system", arm.system_prompt());
    let user = match task.kind.as_str() {
        "edit" => {
            let base = task.base_code.clone().ok_or("edit task without base_code")?;
            let picks = d3_live_cli::ai::picks_of(&request_for(task, &base))?;
            let selection =
                picks.into_iter().filter(|p| task.selected_ids.iter().any(|id| p["id"] == *id)).collect();
            let er = EditRequest {
                dialect: Dialect::D3,
                code: base,
                instruction: task.prompt.clone(),
                data: task.data.clone(),
                state: json!({}),
                selection,
                constraints: Constraints::default(),
                max_repairs: 0,
            };
            edit_messages(&er).pop().ok_or("no edit turn")?
        }
        "image" => {
            let ir = ImageRequest {
                image: load_reference_image(task)?,
                data: task.data.clone(),
                prompt: task.prompt.clone(),
                width: task.width,
                height: task.height,
                max_repairs: 0,
                visual_turns: 0,
            };
            first_messages(&ir).pop().ok_or("no image turn")?
        }
        _ => {
            let data = task.data.to_string();
            let data = if data.len() <= 6000 { format!("data = {data}") } else { describe_data(&task.data) };
            Message::text(
                "user",
                format!("{}\n\nThe svg is {}x{} (theme: {}).\n{data}", task.prompt, task.width, task.height, task.theme),
            )
        }
    };
    Ok(vec![system, user])
}

fn validation_diagnostics(task: &D3EvalTask, code: &str) -> Vec<Value> {
    let req = request_for(task, code);
    let mut validate = d3_live_cli::ai::validator(&req);
    validate(code).diagnostics
}

/// Runs one cell.
pub fn run_cell(task: &D3EvalTask, arm: Arm, opts: &RunOptions) -> Cell {
    let started = std::time::Instant::now();
    let mut cell = Cell {
        task: task.id.clone(),
        family: task.family.clone(),
        kind: task.kind.clone(),
        arm,
        first: TaskScoreReport::failed(task, "not run".into()),
        repaired: None,
        code: String::new(),
        first_code: String::new(),
        judge: None,
        error: None,
        seconds: 0.0,
    };
    let result: Result<(), String> = (|| {
        let mut turns = first_turns(task, arm)?;
        let mock = fenced(&task.reference_code);
        let m = model(opts, false, &mock)?;
        let reply = complete_with_retry(&m, &turns)?;
        cell.first_code = extract_code(&reply, Dialect::D3);
        cell.code = cell.first_code.clone();
        cell.first = score_task(task, &cell.first_code);
        if opts.repair && (!cell.first.passed || !cell.first.lint.is_empty()) {
            let diagnostics = validation_diagnostics(task, &cell.first_code);
            let errors: Vec<Value> =
                diagnostics.iter().filter(|d| d["severity"] == "error").cloned().collect();
            let mut problems = cell.first.failures.clone();
            problems.extend(cell.first.lint.iter().cloned());
            turns.push(Message::text("assistant", reply));
            turns.push(repair_message(Dialect::D3, &errors, &problems));
            let m = model(opts, false, &mock)?;
            let reply = complete_with_retry(&m, &turns)?;
            cell.code = extract_code(&reply, Dialect::D3);
            cell.repaired = Some(score_task(task, &cell.code));
        }
        Ok(())
    })();
    cell.error = result.err();
    if cell.error.is_none() && (opts.judge || opts.render) {
        match render_png(task, &cell.code) {
            Ok(png) => {
                let dir = opts.out.join(arm.name());
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(dir.join(format!("{}.png", task.id)), &png);
                if opts.judge {
                    cell.judge = Some(judge(task, &png, opts).unwrap_or_else(|e| json!({"error": e})));
                }
            }
            Err(e) => {
                if opts.judge {
                    cell.judge = Some(json!({"error": e}));
                }
            }
        }
    }
    cell.seconds = (started.elapsed().as_secs_f64() * 10.0).round() / 10.0;
    cell
}

fn render_png(task: &D3EvalTask, code: &str) -> Result<Vec<u8>, String> {
    let req = request_for(task, code);
    let out = on_big_stack(move || ::d3_live::render(&req)).map_err(|d| format!("{}: {}", d.code, d.message))?;
    d3_live_cli::png::svg_to_png(out.svg(), 1.0)
}

/// VLM judge scores for a render: the four dimensions (1-5), their mean, and notes.
fn judge(task: &D3EvalTask, png: &[u8], opts: &RunOptions) -> Result<Value, String> {
    let mut parts = vec![Part::Text(format!(
        "Request:\n{}\n\nData: {}\n\nThe chart as rendered:",
        task.prompt,
        describe_data(&task.data)
    ))];
    parts.push(Part::Image("image/png".into(), d3_live_cli::encode_base64(png)));
    if task.kind == "image" {
        let (mime, b64) = load_reference_image(task)?;
        parts.push(Part::Text("The reference image it should match:".into()));
        parts.push(Part::Image(mime, b64));
    }
    let turns = vec![Message::text("system", JUDGE_SYSTEM_PROMPT), Message { role: "user".into(), parts }];
    let m = model(opts, true, MOCK_JUDGE_REPLY)?;
    let reply = complete_with_retry(&m, &turns)?;
    let v = extract_json_block(&reply).ok_or_else(|| format!("judge reply had no JSON: {}", truncate(&reply, 200)))?;
    let mut out = json!({});
    let mut sum = 0.0;
    for d in JUDGE_DIMENSIONS {
        let s = v[d].as_f64().ok_or_else(|| format!("judge reply missing `{d}`"))?.clamp(1.0, 5.0);
        out[d] = json!(s);
        sum += s;
    }
    out["mean"] = json!((sum / 4.0 * 100.0).round() / 100.0);
    out["notes"] = v.get("notes").cloned().unwrap_or(Value::Null);
    Ok(out)
}

fn truncate(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Runs every selected `(task, arm)` cell with `opts.jobs` workers, in corpus order.
pub fn run_suite(tasks: &[D3EvalTask], opts: &RunOptions) -> Vec<Cell> {
    let jobs: Vec<(usize, &D3EvalTask, Arm)> = tasks
        .iter()
        .flat_map(|t| opts.arms.iter().map(move |a| (t, *a)))
        .enumerate()
        .map(|(i, (t, a))| (i, t, a))
        .collect();
    let queue = Mutex::new(jobs.into_iter());
    let results = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..opts.jobs.max(1) {
            s.spawn(|| loop {
                let next = queue.lock().unwrap().next();
                let Some((i, task, arm)) = next else { break };
                let cell = run_cell(task, arm, opts);
                eprintln!(
                    "  {:<8} {:<32} {} -> {}{}",
                    arm.name(),
                    task.id,
                    if cell.first.passed { "PASS" } else { "FAIL" },
                    if cell.final_report().passed { "PASS" } else { "FAIL" },
                    cell.error.as_deref().map(|e| format!("  ({})", truncate(e, 120))).unwrap_or_default()
                );
                results.lock().unwrap().push((i, cell));
            });
        }
    });
    let mut cells = results.into_inner().unwrap();
    cells.sort_by_key(|(i, _)| *i);
    cells.into_iter().map(|(_, c)| c).collect()
}

const USAGE: &str = "d3_eval_scorer --generate [--provider mock|gemini|gemini-native|openai|anthropic|ollama] \
[--model <id>] [--judge-model <id>] [--arm vanilla|guided|both] [--repair] [--render] [--judge] \
[--jobs <n>] [--tasks <id,id,...>] [--corpus <corpus.json>] [--out <dir>]";

pub fn parse_args(argv: &[String]) -> Result<RunOptions, String> {
    let mut o = RunOptions::default();
    let mut it = argv.iter().peekable();
    while let Some(arg) = it.next() {
        let (key, inline) = match arg.split_once('=') {
            Some((k, v)) if k.starts_with("--") => (k.to_string(), Some(v.to_string())),
            _ => (arg.clone(), None),
        };
        let mut value = || inline.clone().or_else(|| it.next().cloned()).ok_or(format!("{key} needs a value"));
        match key.as_str() {
            "--generate" => {}
            "--provider" => o.provider = value()?,
            "--model" => o.model = Some(value()?),
            "--judge-model" => o.judge_model = Some(value()?),
            "--arm" => {
                o.arms = match value()?.as_str() {
                    "vanilla" => vec![Arm::Vanilla],
                    "guided" => vec![Arm::Guided],
                    "both" | "all" => vec![Arm::Vanilla, Arm::Guided],
                    other => return Err(format!("unknown arm `{other}`")),
                }
            }
            "--repair" => o.repair = true,
            "--render" => o.render = true,
            "--judge" => o.judge = true,
            "--jobs" => o.jobs = value()?.parse().map_err(|_| "--jobs needs a number")?,
            "--tasks" => o.tasks = value()?.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            "--corpus" => o.corpus = PathBuf::from(value()?),
            "--out" => o.out = PathBuf::from(value()?),
            "-h" | "--help" => return Err(USAGE.to_string()),
            other => return Err(format!("unknown flag `{other}`\n{USAGE}")),
        }
    }
    Ok(o)
}

/// `--generate` entry point; returns the exit code.
pub fn main(argv: &[String]) -> i32 {
    let opts = match parse_args(argv) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let corpus = match load_corpus(&opts.corpus) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let tasks: Vec<D3EvalTask> = corpus
        .tasks
        .into_iter()
        .filter(|t| opts.tasks.is_empty() || opts.tasks.iter().any(|p| t.id.starts_with(p.as_str())))
        .collect();
    if let Err(e) = std::fs::create_dir_all(&opts.out) {
        eprintln!("cannot create {}: {e}", opts.out.display());
        return 2;
    }
    eprintln!(
        "D3-Live evals: {} tasks x {} arm(s), provider {} {}",
        tasks.len(),
        opts.arms.len(),
        opts.provider,
        opts.model.as_deref().unwrap_or("(default model)")
    );
    let cells = run_suite(&tasks, &opts);
    let namespace = symbols::engine_namespace();
    let summary = report::summarize(&cells, &namespace, &opts);
    match report::write(&opts.out, &cells, &summary) {
        Ok(md) => {
            println!("{md}");
            eprintln!("Report: {}", opts.out.join("report.md").display());
            0
        }
        Err(e) => {
            eprintln!("failed to write report: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(extra: &[&str]) -> RunOptions {
        let mut argv: Vec<String> = vec!["--generate".into(), "--provider=mock".into()];
        argv.extend(extra.iter().map(|s| s.to_string()));
        let mut o = parse_args(&argv).expect("args");
        o.out = std::env::var("TEST_TMPDIR").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir()).join("d3_evals_mock");
        o
    }

    #[test]
    fn parses_flags() {
        let o = parse_args(&[
            "--generate".into(),
            "--provider".into(),
            "gemini".into(),
            "--model=gemini-x".into(),
            "--arm=guided".into(),
            "--repair".into(),
            "--judge".into(),
            "--jobs".into(),
            "2".into(),
            "--tasks=d3_01,d3_25".into(),
        ])
        .unwrap();
        assert_eq!(o.provider, "gemini");
        assert_eq!(o.model.as_deref(), Some("gemini-x"));
        assert_eq!(o.arms, [Arm::Guided]);
        assert!(o.repair && o.judge && !o.render);
        assert_eq!(o.jobs, 2);
        assert_eq!(o.tasks, ["d3_01", "d3_25"]);
        assert!(parse_args(&["--arm=nope".into()]).is_err());
    }

    #[test]
    fn arms_differ_only_in_guidance() {
        assert!(!Arm::Vanilla.system_prompt().contains("D3-Live"));
        let guided = Arm::Guided.system_prompt();
        assert!(guided.contains("D3-Live") && guided.contains("# D3-Live authoring guide"));
    }

    #[test]
    fn mock_run_covers_every_task_kind_end_to_end() {
        // One generate, one interactive, one edit and one image task, both arms, with repair and
        // the judge: the mock replays reference code, so every cell passes on the first try.
        let o = opts(&["--arm=both", "--repair", "--judge", "--tasks=d3_25,d3_30,d3_35,d3_38", "--jobs=2"]);
        let corpus = load_corpus(&o.corpus).unwrap();
        let tasks: Vec<D3EvalTask> =
            corpus.tasks.into_iter().filter(|t| o.tasks.iter().any(|p| t.id.starts_with(p.as_str()))).collect();
        assert_eq!(tasks.len(), 4);
        let cells = run_suite(&tasks, &o);
        assert_eq!(cells.len(), 8);
        for c in &cells {
            assert!(c.error.is_none(), "{}: {:?}", c.task, c.error);
            assert!(c.first.passed, "{} {:?}: {:?}", c.task, c.arm, c.first.failures);
            assert!(c.repaired.is_none(), "passing lint-clean cells need no repair");
            assert_eq!(c.judge.as_ref().unwrap()["mean"], 5.0);
        }
        let summary = report::summarize(&cells, &symbols::engine_namespace(), &o);
        let md = report::write(&o.out, &cells, &summary).unwrap();
        assert!(md.contains("| guided | 4 | 4 (100%) | 4 (100%) |"), "{md}");
        assert!(o.out.join("results.json").is_file());
        assert!(o.out.join("index.html").is_file());
        assert!(o.out.join("guided").join("d3_38_image_bar.png").is_file());
    }

    #[test]
    fn repair_turn_runs_when_the_first_try_fails() {
        let o = opts(&["--arm=vanilla", "--repair"]);
        let corpus = load_corpus(&o.corpus).unwrap();
        let mut task = corpus.tasks[0].clone();
        // The mock replays reference code, so a task whose expectations the reference misses fails
        // first, gets one repair turn, and fails again with the same report.
        task.expectations.min_marks = 10_000;
        let cell = run_cell(&task, Arm::Vanilla, &o);
        assert!(cell.error.is_none(), "{:?}", cell.error);
        assert!(!cell.first.passed);
        let repaired = cell.repaired.expect("repair turn");
        assert!(!repaired.passed);
        assert!(repaired.failures.iter().any(|f| f.contains("min_marks")));
    }
}

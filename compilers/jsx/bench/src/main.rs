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

//! In-process ("warm") benchmark of the JSX compiler over the tutorial routes.
//!
//! Every `NN_*.tsx` under `<src>/jsx` is compiled the way the bundler compiles
//! it -- `parity`, scripting on, trusted, `resolve_dir` = `<src>`, the route's
//! `.mock.json` as initial state when it has one -- from an in-memory resolver
//! filled before any clock starts. After `--warmup` untimed rounds, every
//! route is compiled once per round for `--iterations` rounds, interleaved so
//! that one route's samples are spread over the whole run rather than taken
//! back to back. Each sample is one whole [`compile`] call: parse, limits,
//! name resolution, lowering, serialization, and the compile thread it all
//! runs on.
//!
//! The result is JSON on stdout: per-route `min`/`median`/`p95`/`mean` in
//! microseconds and the output size, plus the same statistics for one round
//! over all routes. With `--phases` every sample is taken through
//! `compile_with_timings` instead, and each route (and the all-routes round)
//! also reports the median of every phase -- parse, limits, semantic,
//! modules, lower, script, finish, serialize, thread -- so a change in the
//! whole-call number can be attributed. `bench/run.py` drives this binary
//! next to the cold runs and the TypeScript baseline and renders the table.
//!
//! Every route also reports `allocations` and `allocated_bytes`: the heap
//! allocations one compile makes through Rust's global allocator (`String`,
//! `Vec`, `Box`, the AST arena's chunks -- not the protobuf kernel's: upb's
//! arenas allocate on their own side), counted over one compile after the
//! warm-up and before the timed rounds. Unlike a time, the count has no
//! noise: a change that allocates less shows as a smaller number, run to
//! run, on any machine.
//!
//! Only a `-c opt` build measures the compiler; `run.py` refuses anything else.

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Instant;

use aether_compiler::{
    compile, compile_with_timings, preload_dependencies, CompileOptions, CompilerProfile,
    DiagnosticSink, MemoryFileResolver, PhaseTimings, Source, Trust,
};

const USAGE: &str = "Usage: aether_compiler_bench --src <app/src> [--routes <dir>] \
[--iterations N] [--warmup N] [--filter <substring>] [--phases] [--alloc-sites]";

/// The system allocator, counting calls and bytes while [`COUNTING`] is set.
/// Off, it costs the timed rounds one predictable load per allocation.
struct CountingAllocator;

static COUNTING: AtomicBool = AtomicBool::new(false);
static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static ALLOCATED_BYTES: AtomicU64 = AtomicU64::new(0);

/// `--alloc-sites`: while set, every counted allocation records the return
/// addresses of the frames that made it. Slow (a stack walk per allocation)
/// and for finding where allocations come from, not for timing.
static PROBING: AtomicBool = AtomicBool::new(false);
/// Re-entrancy guard: recording a stack allocates too.
static IN_PROBE: AtomicBool = AtomicBool::new(false);
/// Frames captured per allocation; the innermost few are the allocator's.
const STACK_DEPTH: usize = 24;
/// stack (return addresses, innermost first) → (allocations, bytes).
static STACKS: Mutex<Option<HashMap<Vec<usize>, (u64, u64)>>> = Mutex::new(None);

/// The return addresses up the stack, innermost first, by following frame
/// pointers (the toolchain keeps them). The standard library's symbolizer
/// cannot see this binary's symbols and glibc's `backtrace` cannot load its
/// unwinder here, so the addresses are written out raw and
/// `bench/alloc_sites.py` names them with `addr2line`.
#[inline(never)]
fn return_addresses(out: &mut [usize]) -> usize {
    let mut frame: usize;
    // SAFETY: reads a register.
    unsafe { std::arch::asm!("mov {}, rbp", out(reg) frame, options(nomem, nostack)) };
    let mut n = 0;
    while n < out.len() && frame != 0 && frame % 8 == 0 {
        // SAFETY: `frame` is a frame pointer of this thread's live stack: it
        // came from `rbp` or from the saved `rbp` of the frame below, and
        // each step is checked to move up the stack by less than a megabyte.
        let (next, ret) = unsafe { (*(frame as *const usize), *((frame + 8) as *const usize)) };
        if ret == 0 {
            break;
        }
        out[n] = ret;
        n += 1;
        if next <= frame || next - frame > 1 << 20 {
            break;
        }
        frame = next;
    }
    n
}

impl CountingAllocator {
    #[inline(always)]
    fn note(bytes: usize) {
        if COUNTING.load(Relaxed) {
            ALLOCATIONS.fetch_add(1, Relaxed);
            ALLOCATED_BYTES.fetch_add(bytes as u64, Relaxed);
            if PROBING.load(Relaxed) {
                Self::attribute(bytes);
            }
        }
    }

    #[inline(never)]
    fn attribute(bytes: usize) {
        if IN_PROBE.swap(true, Relaxed) {
            return;
        }
        let mut buffer = [0usize; STACK_DEPTH];
        let depth = return_addresses(&mut buffer);
        let stack: Vec<usize> = buffer[..depth].to_vec();
        if let Ok(mut guard) = STACKS.lock() {
            let entry = guard.get_or_insert_with(HashMap::new).entry(stack).or_insert((0, 0));
            entry.0 += 1;
            entry.1 += bytes as u64;
        }
        IN_PROBE.store(false, Relaxed);
    }
}

/// The address this executable is loaded at (its first mapping in
/// `/proc/self/maps`), so a return address becomes an offset `addr2line`
/// understands.
fn load_base() -> usize {
    let exe = std::env::current_exe().ok();
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
    maps.lines()
        .filter(|line| exe.as_ref().is_some_and(|e| line.ends_with(&*e.to_string_lossy())))
        .filter_map(|line| line.split('-').next())
        .filter_map(|start| usize::from_str_radix(start, 16).ok())
        .min()
        .unwrap_or(0)
}

/// Compiles every route once with attribution on and prints one line per
/// distinct stack: `allocations bytes offset,offset,...` (innermost first,
/// as hex offsets into this executable). `bench/alloc_sites.py` turns the
/// lines into a table of source sites.
fn report_allocation_sites(routes: &[Route], src: &Path) {
    let base = load_base();
    PROBING.store(true, Relaxed);
    for route in routes {
        count_allocations(route, src);
    }
    PROBING.store(false, Relaxed);
    let stacks = STACKS.lock().ok().and_then(|mut g| g.take()).unwrap_or_default();
    let mut rows: Vec<(Vec<usize>, (u64, u64))> = stacks.into_iter().collect();
    rows.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then_with(|| a.0.cmp(&b.0)));
    println!(
        "# exe {}",
        std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default()
    );
    println!("# routes {}", routes.len());
    for (stack, (count, bytes)) in &rows {
        let offsets: Vec<String> =
            stack.iter().map(|ip| format!("{:x}", ip.wrapping_sub(base))).collect();
        println!("{count} {bytes} {}", offsets.join(","));
    }
}

// SAFETY: every method forwards to `System` unchanged; the counters are
// bookkeeping on the side.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        Self::note(layout.size());
        System.alloc(layout)
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        Self::note(layout.size());
        System.alloc_zeroed(layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        Self::note(new_size);
        System.realloc(ptr, layout, new_size)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

/// The allocations and bytes one compile of `route` makes.
fn count_allocations(route: &Route, src: &Path) -> (u64, u64) {
    ALLOCATIONS.store(0, Relaxed);
    ALLOCATED_BYTES.store(0, Relaxed);
    COUNTING.store(true, Relaxed);
    compile_once(route, src, false);
    COUNTING.store(false, Relaxed);
    (ALLOCATIONS.load(Relaxed), ALLOCATED_BYTES.load(Relaxed))
}

/// The phases `PhaseTimings::entries` reports, in that order; `total` is the
/// whole-call sample already reported and is left out.
const PHASES: [&str; 9] =
    ["parse", "limits", "semantic", "modules", "lower", "script", "finish", "serialize", "thread"];

/// One route of the corpus, with everything a compile reads already in memory.
struct Route {
    name: String,
    path: PathBuf,
    source_bytes: usize,
    resolver: MemoryFileResolver,
    initial_state: Option<serde_json::Value>,
}

/// The value after `args[i]`, or a usage error when the flag is last.
fn value_of(args: &[String], i: usize) -> &str {
    args.get(i + 1).map(String::as_str).unwrap_or_else(|| {
        eprintln!("{} requires a value\n{USAGE}", args[i]);
        std::process::exit(1)
    })
}

/// `routes_dir`'s `NN_*.tsx` files, sorted by name, narrowed by `filter`.
fn corpus(routes_dir: &Path, filter: Option<&str>) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(routes_dir)
        .unwrap_or_else(|e| {
            eprintln!("cannot read {}: {e}", routes_dir.display());
            std::process::exit(1)
        })
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let numbered = name.len() > 3
                && name.as_bytes()[..2].iter().all(u8::is_ascii_digit)
                && name.as_bytes()[2] == b'_'
                && name.ends_with(".tsx");
            numbered && filter.map_or(true, |f| name.contains(f))
        })
        .collect();
    paths.sort();
    paths
}

fn load_route(path: &Path, src: &Path) -> Route {
    let files = preload_dependencies(path, Some(src)).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1)
    });
    let source_bytes = files.get(path).map_or(0, String::len);
    let mock = path.with_extension("mock.json");
    let initial_state =
        std::fs::read_to_string(&mock).ok().and_then(|text| serde_json::from_str(&text).ok());
    Route {
        name: path.file_stem().and_then(|s| s.to_str()).unwrap_or("?").to_owned(),
        path: path.to_path_buf(),
        source_bytes,
        resolver: MemoryFileResolver::new(files),
        initial_state,
    }
}

/// One compile of `route`; the sample in microseconds, the output size and,
/// when `phases` is on, the phase breakdown of that same compile. A compile
/// that fails ends the benchmark: a number for a route that did not compile
/// would measure nothing.
fn compile_once(route: &Route, src: &Path, phases: bool) -> (u64, usize, Option<PhaseTimings>) {
    let opts = CompileOptions {
        profile: CompilerProfile::Parity,
        scripting: true,
        trust: Trust::Trusted,
        resolve_dir: Some(src),
        initial_state: route.initial_state.as_ref(),
        component_libraries: &[],
    };
    let mut sink = DiagnosticSink::new();
    let source = Source::File { path: &route.path };
    let (result, elapsed, timings) = if phases {
        let (result, timings) = compile_with_timings(source, &route.resolver, &opts, &mut sink);
        (result, timings.total, Some(timings))
    } else {
        let start = Instant::now();
        let result = compile(source, &route.resolver, &opts, &mut sink);
        (result, start.elapsed(), None)
    };
    match result {
        Ok(bytes) => (elapsed.as_micros() as u64, bytes.len(), timings),
        Err(e) => {
            eprintln!("{} did not compile: {}", route.name, e.describe(&sink));
            std::process::exit(2)
        }
    }
}

/// Per-phase samples in microseconds, one vector per entry of [`PHASES`].
type PhaseSamples = Vec<Vec<u64>>;

fn new_phase_samples(capacity: usize) -> PhaseSamples {
    vec![Vec::with_capacity(capacity); PHASES.len()]
}

/// Appends one compile's phases to `samples`, in [`PHASES`] order. `entries`
/// ends with `total`, which the zip leaves out.
fn push_phases(samples: &mut PhaseSamples, timings: &PhaseTimings) {
    for (slot, (name, duration)) in samples.iter_mut().zip(timings.entries()) {
        debug_assert_ne!(name, "total");
        slot.push(duration.as_micros() as u64);
    }
}

/// `{phase: median_us}` for the samples, in [`PHASES`] order.
fn phase_report(samples: &mut PhaseSamples) -> serde_json::Value {
    let mut out = serde_json::Map::new();
    for (name, slot) in PHASES.iter().zip(samples.iter_mut()) {
        slot.sort_unstable();
        out.insert((*name).to_owned(), serde_json::json!(percentile(slot, 50.0)));
    }
    serde_json::Value::Object(out)
}

/// `a + b`, phase by phase.
fn add_timings(a: &PhaseTimings, b: &PhaseTimings) -> PhaseTimings {
    PhaseTimings {
        parse: a.parse + b.parse,
        limits: a.limits + b.limits,
        semantic: a.semantic + b.semantic,
        modules: a.modules + b.modules,
        lower: a.lower + b.lower,
        script: a.script + b.script,
        finish: a.finish + b.finish,
        serialize: a.serialize + b.serialize,
        thread: a.thread + b.thread,
        total: a.total + b.total,
    }
}

/// The `p`-th percentile of `sorted` (nearest rank).
fn percentile(sorted: &[u64], p: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let rank = ((p / 100.0) * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

fn stats(samples: &mut [u64]) -> serde_json::Value {
    samples.sort_unstable();
    let mean = samples.iter().sum::<u64>() as f64 / samples.len().max(1) as f64;
    serde_json::json!({
        "min_us": samples.first().copied().unwrap_or(0),
        "median_us": percentile(samples, 50.0),
        "p95_us": percentile(samples, 95.0),
        "mean_us": mean.round() as u64,
        "samples": samples.len(),
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut src = "";
    let mut routes_dir: Option<&str> = None;
    let mut iterations: usize = 200;
    let mut warmup: usize = 20;
    let mut filter: Option<&str> = None;
    let mut phases = false;
    let mut alloc_sites = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--alloc-sites" => {
                alloc_sites = true;
                i += 1;
                continue;
            }
            "--src" => src = value_of(&args, i),
            "--routes" => routes_dir = Some(value_of(&args, i)),
            "--iterations" => iterations = value_of(&args, i).parse().unwrap_or(iterations),
            "--warmup" => warmup = value_of(&args, i).parse().unwrap_or(warmup),
            "--filter" => filter = Some(value_of(&args, i)),
            "--phases" => {
                phases = true;
                i += 1;
                continue;
            }
            other => {
                eprintln!("Unknown argument: {other}\n{USAGE}");
                std::process::exit(1);
            }
        }
        i += 2;
    }
    if src.is_empty() {
        eprintln!("{USAGE}");
        std::process::exit(1);
    }
    let src = Path::new(src);
    let routes_dir = routes_dir.map_or_else(|| src.join("jsx"), PathBuf::from);
    let routes: Vec<Route> =
        corpus(&routes_dir, filter).iter().map(|p| load_route(p, src)).collect();
    if routes.is_empty() {
        eprintln!("no NN_*.tsx routes under {}", routes_dir.display());
        std::process::exit(1);
    }

    // Untimed rounds: page in the binary, fill the image-metadata cache and
    // the allocator, let the CPU clock settle.
    let mut output_bytes = vec![0usize; routes.len()];
    for _ in 0..warmup {
        for (idx, route) in routes.iter().enumerate() {
            output_bytes[idx] = compile_once(route, src, phases).1;
        }
    }

    if alloc_sites {
        report_allocation_sites(&routes, src);
        return;
    }

    // One counted compile per route, warm.
    let allocations: Vec<(u64, u64)> =
        routes.iter().map(|route| count_allocations(route, src)).collect();

    // Timed rounds, interleaved across routes.
    let mut per_route: Vec<Vec<u64>> = vec![Vec::with_capacity(iterations); routes.len()];
    let mut per_round: Vec<u64> = Vec::with_capacity(iterations);
    let mut route_phases: Vec<PhaseSamples> =
        (0..routes.len()).map(|_| new_phase_samples(iterations)).collect();
    let mut round_phases: PhaseSamples = new_phase_samples(iterations);
    for _ in 0..iterations {
        let mut round_total = 0;
        let mut round_timings = PhaseTimings::default();
        for (idx, route) in routes.iter().enumerate() {
            let (us, _, timings) = compile_once(route, src, phases);
            per_route[idx].push(us);
            round_total += us;
            if let Some(timings) = timings {
                push_phases(&mut route_phases[idx], &timings);
                round_timings = add_timings(&round_timings, &timings);
            }
        }
        per_round.push(round_total);
        if phases {
            push_phases(&mut round_phases, &round_timings);
        }
    }

    let route_reports: Vec<serde_json::Value> = routes
        .iter()
        .enumerate()
        .map(|(idx, route)| {
            let mut report = stats(&mut per_route[idx]);
            report["name"] = serde_json::json!(route.name);
            report["source_bytes"] = serde_json::json!(route.source_bytes);
            report["output_bytes"] = serde_json::json!(output_bytes[idx]);
            report["allocations"] = serde_json::json!(allocations[idx].0);
            report["allocated_bytes"] = serde_json::json!(allocations[idx].1);
            if phases {
                report["phases_median_us"] = phase_report(&mut route_phases[idx]);
            }
            report
        })
        .collect();
    let mut all_routes = stats(&mut per_round);
    all_routes["allocations"] = serde_json::json!(allocations.iter().map(|a| a.0).sum::<u64>());
    all_routes["allocated_bytes"] = serde_json::json!(allocations.iter().map(|a| a.1).sum::<u64>());
    if phases {
        all_routes["phases_median_us"] = phase_report(&mut round_phases);
    }
    let report = serde_json::json!({
        "tool": "aether_compiler_bench",
        "iterations": iterations,
        "warmup": warmup,
        "phases": phases,
        "routes": route_reports,
        "all_routes": all_routes,
    });
    println!("{}", serde_json::to_string_pretty(&report).expect("report is plain JSON"));
}

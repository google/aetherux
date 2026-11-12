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

//! High-Performance Native Benchmark Client & Compiler Profiler for AetherUX.
//!
//! Measures:
//! 1. Live route telemetry over zero-copy TCP sockets with Server-Timing parsing.
//! 2. Comparative In-Process Markdown Compilation (Legacy Webview vs. New Pure Protobuf).

use aether_md_compiler;
use protobuf::Serialize as ProtoSerialize;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const ROUTES: &[&str] = &[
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
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteBenchmarkResult {
    pub route: String,
    pub status_code: u16,
    pub html_bytes: usize,
    pub pb_bytes: usize,
    pub io_avg_ms: f64,
    pub compile_avg_ms: f64,
    pub resolve_avg_ms: f64,
    pub ssr_avg_ms: f64,
    pub e2e_avg_ms: f64,
    pub e2e_median_ms: f64,
    pub e2e_p95_ms: f64,
    pub cache_tier: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarkdownBenchmarkResult {
    pub file_name: String,
    pub doc_title: String,
    pub iterations: usize,
    pub compile_mean_us: f64,
    pub compile_median_us: f64,
    pub compile_p95_us: f64,
    pub pb_bytes: usize,
    pub ssr_html_bytes: usize,
}

pub struct HttpResponse {
    pub status_code: u16,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

fn parse_server_timing(timing_hdr: &str) -> HashMap<String, (f64, String)> {
    let mut map = HashMap::new();
    for part in timing_hdr.split(',') {
        let tokens: Vec<&str> = part.trim().split(';').collect();
        if tokens.is_empty() {
            continue;
        }
        let name = tokens[0].trim().to_string();
        let mut dur = 0.0;
        let mut desc = String::new();
        for t in &tokens[1..] {
            let t = t.trim();
            if let Some(val) = t.strip_prefix("dur=") {
                dur = val.parse::<f64>().unwrap_or(0.0);
            } else if let Some(val) = t.strip_prefix("desc=") {
                desc = val.trim_matches('"').to_string();
            }
        }
        map.insert(name, (dur, desc));
    }
    map
}

fn execute_request(
    reader: &mut BufReader<TcpStream>,
    stream: &mut TcpStream,
    host: &str,
    path: &str,
    cookie: Option<&str>,
    is_force_recompile: bool,
) -> Result<HttpResponse, Box<dyn std::error::Error>> {
    let mut req_str = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nAccept: text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8\r\nConnection: keep-alive\r\n",
        path, host
    );
    if let Some(c) = cookie {
        req_str.push_str(&format!("Cookie: {}\r\n", c));
    }
    if is_force_recompile {
        req_str.push_str("Cache-Control: no-cache\r\nPragma: no-cache\r\n");
    }
    req_str.push_str("\r\n");

    stream.write_all(req_str.as_bytes())?;
    stream.flush()?;

    let mut status_line = String::new();
    reader.read_line(&mut status_line)?;
    let status_parts: Vec<&str> = status_line.split_whitespace().collect();
    let status_code: u16 =
        if status_parts.len() >= 2 { status_parts[1].parse().unwrap_or(0) } else { 0 };

    let mut headers = HashMap::new();
    let mut content_length = 0usize;
    let mut is_chunked = false;

    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let k_lower = k.trim().to_ascii_lowercase();
            let v_clean = v.trim().to_string();
            if k_lower == "content-length" {
                content_length = v_clean.parse().unwrap_or(0);
            } else if k_lower == "transfer-encoding"
                && v_clean.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            }
            headers.insert(k_lower, v_clean);
        }
    }

    let mut body = Vec::new();
    if is_chunked {
        loop {
            let mut chunk_size_str = String::new();
            reader.read_line(&mut chunk_size_str)?;
            let chunk_size = usize::from_str_radix(chunk_size_str.trim(), 16).unwrap_or(0);
            if chunk_size == 0 {
                let mut crlf = [0u8; 2];
                let _ = reader.read_exact(&mut crlf);
                break;
            }
            let mut chunk_buf = vec![0u8; chunk_size];
            reader.read_exact(&mut chunk_buf)?;
            body.extend_from_slice(&chunk_buf);
            let mut crlf = [0u8; 2];
            let _ = reader.read_exact(&mut crlf);
        }
    } else if content_length > 0 {
        body.resize(content_length, 0);
        reader.read_exact(&mut body)?;
    }

    Ok(HttpResponse { status_code, headers, body })
}

pub fn benchmark_route(
    addr: &str,
    host: &str,
    route: &str,
    iterations: usize,
    force_recompile: bool,
    client_cache_cookie: &str,
) -> Option<RouteBenchmarkResult> {
    let mut stream = TcpStream::connect(addr).ok()?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

    let mut reader = BufReader::with_capacity(65536, stream.try_clone().ok()?);

    let path = if force_recompile {
        format!("/{}?force_recompile=true", route.trim_start_matches('/'))
    } else {
        format!("/{}", route.trim_start_matches('/'))
    };

    let cookie_opt = if !client_cache_cookie.is_empty() { Some(client_cache_cookie) } else { None };

    // Pre-warm request
    let _ = execute_request(&mut reader, &mut stream, host, &path, cookie_opt, force_recompile);

    let mut e2e_latencies = Vec::with_capacity(iterations);
    let mut io_times = Vec::with_capacity(iterations);
    let mut compile_times = Vec::with_capacity(iterations);
    let mut resolve_times = Vec::with_capacity(iterations);
    let mut ssr_times = Vec::with_capacity(iterations);
    let mut html_size = 0usize;
    let mut pb_size = 0usize;
    let mut cache_tier = "Server Memory".to_string();
    let mut status_code = 200u16;

    for _ in 0..iterations {
        let t0 = Instant::now();
        match execute_request(&mut reader, &mut stream, host, &path, cookie_opt, force_recompile) {
            Ok(resp) => {
                let e2e_ms = t0.elapsed().as_secs_f64() * 1000.0;
                e2e_latencies.push(e2e_ms);
                status_code = resp.status_code;
                html_size = resp.body.len();

                if let Some(timing_hdr) = resp.headers.get("server-timing") {
                    let timings = parse_server_timing(timing_hdr);
                    if let Some((io, _)) = timings.get("io") {
                        io_times.push(*io);
                    }
                    if let Some((compile, _)) = timings.get("compile") {
                        compile_times.push(*compile);
                    }
                    if let Some((resolve, _)) = timings.get("resolve") {
                        resolve_times.push(*resolve);
                    }
                    if let Some((ssr, _)) = timings.get("ssr") {
                        ssr_times.push(*ssr);
                    }
                }

                if let Some(c_status) = resp.headers.get("cache-status") {
                    if let Some(detail) = c_status.split("detail=").nth(1) {
                        cache_tier = detail.trim_matches('"').to_string();
                    }
                }
            }
            Err(_) => {
                // Reconnect stream on error
                if let Ok(new_stream) = TcpStream::connect(addr) {
                    let _ = new_stream.set_nodelay(true);
                    if let Ok(new_reader_stream) = new_stream.try_clone() {
                        stream = new_stream;
                        reader = BufReader::with_capacity(65536, new_reader_stream);
                    }
                }
            }
        }
    }

    if e2e_latencies.is_empty() {
        return None;
    }

    e2e_latencies.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median_idx = e2e_latencies.len() / 2;
    let p95_idx = ((e2e_latencies.len() as f64) * 0.95).floor() as usize;

    let e2e_avg_ms = e2e_latencies.iter().sum::<f64>() / (e2e_latencies.len() as f64);
    let e2e_median_ms = e2e_latencies[median_idx.min(e2e_latencies.len() - 1)];
    let e2e_p95_ms = e2e_latencies[p95_idx.min(e2e_latencies.len() - 1)];

    let io_avg_ms = if !io_times.is_empty() {
        io_times.iter().sum::<f64>() / (io_times.len() as f64)
    } else {
        0.0
    };

    let compile_avg_ms = if !compile_times.is_empty() {
        compile_times.iter().sum::<f64>() / (compile_times.len() as f64)
    } else {
        0.0
    };

    let resolve_avg_ms = if !resolve_times.is_empty() {
        resolve_times.iter().sum::<f64>() / (resolve_times.len() as f64)
    } else {
        0.0
    };

    let ssr_avg_ms = if !ssr_times.is_empty() {
        ssr_times.iter().sum::<f64>() / (ssr_times.len() as f64)
    } else {
        0.0
    };

    Some(RouteBenchmarkResult {
        route: route.to_string(),
        status_code,
        html_bytes: html_size,
        pb_bytes: pb_size,
        io_avg_ms,
        compile_avg_ms,
        resolve_avg_ms,
        ssr_avg_ms,
        e2e_avg_ms,
        e2e_median_ms,
        e2e_p95_ms,
        cache_tier,
    })
}

/// Helper to calculate percentile from a sorted slice of u64 microseconds.
fn calc_p95_us(samples: &[u64]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let p95_idx = ((samples.len() as f64) * 0.95).floor() as usize;
    samples[p95_idx.min(samples.len() - 1)] as f64
}

/// Finds the documentation directory across common workspace structures.
fn find_docs_directory(explicit_dir: Option<&str>) -> Option<PathBuf> {
    if let Some(d) = explicit_dir {
        let p = PathBuf::from(d);
        if p.is_dir() {
            return Some(p);
        }
        if let Ok(bwd) = std::env::var("BUILD_WORKING_DIRECTORY") {
            let joined = Path::new(&bwd).join(d);
            if joined.is_dir() {
                return Some(joined);
            }
        }
    }

    if let Ok(env_dir) = std::env::var("AETHER_DOCS_DIR") {
        let p = PathBuf::from(&env_dir);
        if p.is_dir() {
            return Some(p);
        }
        if let Ok(bwd) = std::env::var("BUILD_WORKING_DIRECTORY") {
            let joined = Path::new(&bwd).join(&env_dir);
            if joined.is_dir() {
                return Some(joined);
            }
        }
    }

    if let Ok(bwd) = std::env::var("BUILD_WORKING_DIRECTORY") {
        let p2 = Path::new(&bwd).join("apps/aetherux/src/docs");
        if p2.is_dir() {
            return Some(p2);
        }
    }

    let candidates =
        ["apps/aetherux/src/docs", "../apps/aetherux/src/docs", "../../apps/aetherux/src/docs"];

    for c in &candidates {
        let p = PathBuf::from(c);
        if p.is_dir() {
            return Some(p);
        }
    }

    // Try relative to current executable
    if let Ok(exe) = std::env::current_exe() {
        let mut cur = exe.parent();
        while let Some(parent) = cur {
            let candidate = parent.join("apps/aetherux/src/docs");
            if candidate.is_dir() {
                return Some(candidate);
            }
            cur = parent.parent();
        }
    }

    None
}

/// Runs in-process benchmarks for the Pure Protobuf Markdown compiler and SSR HTML generation.
pub fn run_markdown_benchmarks(docs_dir_opt: Option<&str>, iterations: usize, json_output: bool) {
    let docs_dir = match find_docs_directory(docs_dir_opt) {
        Some(d) => d,
        None => {
            eprintln!(
                "❌ Error: Documentation directory not found. Specify with --docs-dir <path>"
            );
            std::process::exit(1);
        }
    };

    let mut doc_files = Vec::new();
    if let Ok(entries) = fs::read_dir(&docs_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("md") {
                doc_files.push(path);
            }
        }
    }
    doc_files.sort();

    if doc_files.is_empty() {
        eprintln!("❌ Error: No .md files found in directory: {:?}", docs_dir);
        std::process::exit(1);
    }

    if !json_output {
        println!("\n=======================================================================================================================");
        println!(
            " 🚀 AetherUX Pure Protobuf Markdown Compiler Benchmark (Docs: {:?}, N={} iterations)",
            docs_dir, iterations
        );
        println!("=======================================================================================================================");
        println!(
            "{:<28} | {:<24} | {:<16} | {}",
            "Document", "Pure PB Compile", "PB Wire Size", "SSR HTML Size"
        );
        println!("{}+{}+{}+{}", "-".repeat(29), "-".repeat(26), "-".repeat(18), "-".repeat(16),);
    }

    let registry = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();

    let mut results = Vec::new();

    for file_path in &doc_files {
        let file_name =
            file_path.file_name().and_then(|s| s.to_str()).unwrap_or("doc.md").to_string();
        let md_content = match fs::read_to_string(file_path) {
            Ok(c) => c,
            Err(_) => continue,
        };

        let route = format!("/docs/{}", file_name.trim_end_matches(".md"));

        // 1. Warm-up run
        let _ = aether_md_compiler::build_markdown_screen_pure_pb_timed(
            &md_content,
            Some(&file_name),
            Some(&route),
            None,
            "AetherUX",
            &[],
        );

        // 2. Measure Pure Protobuf Compilation
        let mut pure_times = Vec::with_capacity(iterations);
        let mut pure_pb_bytes = 0usize;
        let mut pure_ssr_html_bytes = 0usize;
        let mut doc_title = String::new();

        for _ in 0..iterations {
            let (screen, title, compile_us) =
                aether_md_compiler::build_markdown_screen_pure_pb_timed(
                    &md_content,
                    Some(&file_name),
                    Some(&route),
                    None,
                    "AetherUX",
                    &[],
                );
            pure_times.push(compile_us);
            if pure_pb_bytes == 0 {
                let pb = screen.serialize().unwrap_or_default();
                pure_pb_bytes = pb.len();
                doc_title = title;

                if let Ok(artifacts) = aether_web_ssr::transcode_protobuf_direct_single_pass(
                    &pb,
                    &route,
                    "/_aether/styles.css",
                    "hash",
                    "{}",
                    false,
                    &registry,
                ) {
                    pure_ssr_html_bytes = artifacts.shell_root_html.len();
                }
            }
        }

        pure_times.sort();

        let pure_mean_us = pure_times.iter().sum::<u64>() as f64 / (pure_times.len() as f64);
        let pure_median_us = pure_times[pure_times.len() / 2] as f64;
        let pure_p95_us = calc_p95_us(&pure_times);

        if !json_output {
            let pure_str = format!("{:.1} μs (P95: {:.0} μs)", pure_mean_us, pure_p95_us);

            println!(
                "{:<28} | {:>24} | {:>14} B | {:>13} B",
                file_name, pure_str, pure_pb_bytes, pure_ssr_html_bytes
            );
        }

        results.push(MarkdownBenchmarkResult {
            file_name,
            doc_title,
            iterations,
            compile_mean_us: pure_mean_us,
            compile_median_us: pure_median_us,
            compile_p95_us: pure_p95_us,
            pb_bytes: pure_pb_bytes,
            ssr_html_bytes: pure_ssr_html_bytes,
        });
    }

    if json_output {
        if let Ok(json_str) = serde_json::to_string_pretty(&results) {
            println!("{}", json_str);
        }
    } else if !results.is_empty() {
        let avg_pure_us =
            results.iter().map(|r| r.compile_mean_us).sum::<f64>() / (results.len() as f64);
        let avg_pure_pb = results.iter().map(|r| r.pb_bytes).sum::<usize>() / results.len();
        let avg_html = results.iter().map(|r| r.ssr_html_bytes).sum::<usize>() / results.len();

        println!("{}", "=".repeat(92));
        println!(
            "{:<28} | {:>22.1} μs | {:>14} B | {:>13} B",
            "OVERALL AVERAGE", avg_pure_us, avg_pure_pb, avg_html
        );
        println!("{}", "=".repeat(92));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut host = "localhost:8080".to_string();
    let mut iterations = 100usize;
    let mut force_recompile = false;
    let mut client_cache = String::new();
    let mut single_route = None;
    let mut json_output = false;
    let mut benchmark_markdown = false;
    let mut docs_dir: Option<String> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--host" if i + 1 < args.len() => {
                host = args[i + 1].clone();
                i += 2;
            }
            "-n" | "--iterations" if i + 1 < args.len() => {
                iterations = args[i + 1].parse().unwrap_or(100);
                i += 2;
            }
            "--force-recompile" => {
                force_recompile = true;
                i += 1;
            }
            "--client-cache" if i + 1 < args.len() => {
                client_cache = args[i + 1].clone();
                i += 2;
            }
            "--route" if i + 1 < args.len() => {
                single_route = Some(args[i + 1].clone());
                i += 2;
            }
            "--json" => {
                json_output = true;
                i += 1;
            }
            "--benchmark-markdown" | "--markdown" => {
                benchmark_markdown = true;
                i += 1;
            }
            "--docs-dir" if i + 1 < args.len() => {
                docs_dir = Some(args[i + 1].clone());
                benchmark_markdown = true;
                i += 2;
            }
            _ => {
                i += 1;
            }
        }
    }

    if benchmark_markdown {
        run_markdown_benchmarks(docs_dir.as_deref(), iterations, json_output);
        return;
    }

    let addr = if host.starts_with("http://") {
        host.strip_prefix("http://").unwrap().to_string()
    } else if host.starts_with("https://") {
        host.strip_prefix("https://").unwrap().to_string()
    } else {
        host.clone()
    };

    let clean_host = addr.split(':').next().unwrap_or("localhost");

    let routes_to_test =
        if let Some(ref r) = single_route { vec![r.as_str()] } else { ROUTES.to_vec() };

    if !json_output {
        println!("\n=======================================================================================================================");
        println!(
            " 🚀 AetherUX Native Rust Telemetry Benchmark (Host: {}, Mode: {}, ClientCache: {}, N={})",
            addr, force_recompile, client_cache, iterations
        );
        println!("=======================================================================================================================");
        println!(
            "{:<26} | {:<9} | {:<7} | {:<9} | {:<11} | {:<9} | {:<8} | {:<10} | {}",
            "Route",
            "HTML Size",
            "PB Size",
            "Disk IO",
            "JIT Compile",
            "Web SSR",
            "Resolve",
            "Total E2E",
            "Cache Tier"
        );
        println!(
            "{}+{}+{}+{}+{}+{}+{}+{}+{}",
            "-".repeat(27),
            "-".repeat(11),
            "-".repeat(9),
            "-".repeat(11),
            "-".repeat(13),
            "-".repeat(11),
            "-".repeat(10),
            "-".repeat(12),
            "-".repeat(14),
        );
    }

    let mut results = Vec::new();
    for route in routes_to_test {
        if let Some(res) =
            benchmark_route(&addr, clean_host, route, iterations, force_recompile, &client_cache)
        {
            if !json_output {
                println!(
                    "{:<26} | {:>7} B | {:>5} B | {:>6.2} ms | {:>8.2} ms | {:>6.2} ms | {:>5.2} ms | {:>7.2} ms | {}",
                    res.route, res.html_bytes, res.pb_bytes, res.io_avg_ms, res.compile_avg_ms, res.ssr_avg_ms, res.resolve_avg_ms, res.e2e_avg_ms, res.cache_tier
                );
            }
            results.push(res);
        }
    }

    if json_output {
        if let Ok(json_str) = serde_json::to_string_pretty(&results) {
            println!("{}", json_str);
        }
    } else if !results.is_empty() {
        let avg_html = results.iter().map(|r| r.html_bytes).sum::<usize>() / results.len();
        let avg_pb = results.iter().map(|r| r.pb_bytes).sum::<usize>() / results.len();
        let avg_io = results.iter().map(|r| r.io_avg_ms).sum::<f64>() / (results.len() as f64);
        let avg_compile =
            results.iter().map(|r| r.compile_avg_ms).sum::<f64>() / (results.len() as f64);
        let avg_ssr = results.iter().map(|r| r.ssr_avg_ms).sum::<f64>() / (results.len() as f64);
        let avg_resolve =
            results.iter().map(|r| r.resolve_avg_ms).sum::<f64>() / (results.len() as f64);
        let avg_e2e = results.iter().map(|r| r.e2e_avg_ms).sum::<f64>() / (results.len() as f64);

        println!("{}", "=".repeat(119));
        println!(
            "{:<26} | {:>7} B | {:>5} B | {:>6.2} ms | {:>8.2} ms | {:>6.2} ms | {:>5.2} ms | {:>7.2} ms |",
            "AVERAGE across routes", avg_html, avg_pb, avg_io, avg_compile, avg_ssr, avg_resolve, avg_e2e
        );
        println!("{}", "=".repeat(119));
    }
}

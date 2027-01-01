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

//! Standalone CLI for running the M0 phone game benchmark on host or Android via `adb shell`.
//!
//! Usage: `game_phone_bench [boa|quickjs|both] [seconds=10] [--paced] [--json]`

use game_phone_bench::{format_summary, run, DEFAULT_PARTS};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let paced = args.iter().any(|a| a == "--paced");
    let as_json = args.iter().any(|a| a == "--json");
    let mut engine = "both".to_string();
    let mut seconds: u64 = 10;
    for a in &args {
        if a.starts_with("--") {
            continue;
        }
        if matches!(a.as_str(), "boa" | "quickjs" | "qjs" | "both") {
            engine = a.clone();
        } else if let Ok(s) = a.parse::<u64>() {
            seconds = s;
        } else {
            eprintln!("unknown argument: {a}");
            eprintln!("usage: game_phone_bench [boa|quickjs|both] [seconds=10] [--paced] [--json]");
            std::process::exit(2);
        }
    }
    let parts = std::env::var("PARTS").unwrap_or_else(|_| DEFAULT_PARTS.to_string());
    let engines: Vec<&str> = if engine == "both" {
        vec!["boa", "quickjs"]
    } else {
        vec![engine.as_str()]
    };
    let mut reports = Vec::new();
    for eng in engines {
        match run(eng, seconds, paced, &parts) {
            Ok(r) => {
                if !as_json {
                    println!("{}", format_summary(&r));
                }
                reports.push(r);
            }
            Err(e) => {
                eprintln!("[{eng}] ERROR: {e}");
                std::process::exit(1);
            }
        }
    }
    if reports.len() == 2 {
        let same = reports[0].hash == reports[1].hash && reports[0].tick == reports[1].tick;
        if !as_json {
            println!(
                "determinism: {} ({} vs {})",
                if same { "MATCH" } else { "MISMATCH" },
                reports[0].hash,
                reports[1].hash
            );
        }
    }
    if as_json {
        println!("{}", serde_json::to_string_pretty(&reports).unwrap());
    }
}

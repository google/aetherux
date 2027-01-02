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

//! `aether_render script-host`: runs a package's script module without an app.
//!
//! The module runs in the same engine and under the same limits as on a phone, so a package's own
//! tools can test it. Each line of standard input is a call, and each line of output its result:
//!
//! ```text
//! {"call": "counter.add", "args": [1, "two", {"three": 3}]}
//! {"value": 4}        or {"error": "..."}
//! ```

use aether_client_core_shared::script_modules::{
    call_module, register_kernel_library, register_module, ModuleArg, ModuleLimits, ModuleSpec,
    ModuleValue,
};
use serde_json::{json, Value};
use std::io::{BufRead, Write};

const USAGE: &str = "Usage: aether_render script-host --source <file.js>... [--limits <json>] \
    [--kernels <extension>=<library>,<table symbol>,<abi symbol>,<free symbol>]...";
const MODULE: &str = "script-host";

pub fn run(args: &[String]) -> Result<(), String> {
    let mut sources = Vec::new();
    let mut limits = ModuleLimits::default();
    let mut kernel_extensions = Vec::new();
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        let value = rest.next().ok_or(USAGE)?;
        match flag.as_str() {
            "--source" => sources.push(
                std::fs::read_to_string(value).map_err(|e| format!("cannot read {value}: {e}"))?,
            ),
            "--limits" => limits = ModuleLimits::from_json(value)?,
            "--kernels" => kernel_extensions.push(load_kernels(value)?),
            _ => return Err(format!("unknown argument {flag}\n{USAGE}")),
        }
    }
    if sources.is_empty() {
        return Err(USAGE.to_string());
    }
    register_module(ModuleSpec {
        name: MODULE.to_string(),
        sources,
        chunks: Default::default(),
        limits,
        kernel_extensions,
    })?;
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        let answer = match call(&line) {
            Ok(value) => json!({ "value": value }),
            Err(error) => json!({ "error": error }),
        };
        writeln!(out, "{answer}").and_then(|()| out.flush()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn load_kernels(spec: &str) -> Result<String, String> {
    let (extension, rest) = spec.split_once('=').ok_or(USAGE)?;
    // From the right, because a path may contain commas.
    let parts: Vec<&str> = rest.rsplitn(4, ',').collect();
    let [free, abi, table, library] = parts[..] else { return Err(USAGE.to_string()) };
    // SAFETY: the person running the tool names a library they trust, as an app does by linking
    // one.
    unsafe { register_kernel_library(extension, library, table, abi, free) }?;
    Ok(extension.to_string())
}

fn call(line: &str) -> Result<Value, String> {
    let request: Value = serde_json::from_str(line).map_err(|e| format!("request: {e}"))?;
    let function = request["call"].as_str().ok_or("request: 'call' is missing")?;
    let args = match &request["args"] {
        Value::Null => Vec::new(),
        Value::Array(args) => args.iter().map(argument).collect(),
        _ => return Err("request: 'args' must be a list".to_string()),
    };
    Ok(match call_module(MODULE, function, args)? {
        ModuleValue::Undefined => Value::Null,
        ModuleValue::Bool(b) => json!(b),
        ModuleValue::Number(n) => json!(n),
        ModuleValue::String(s) => json!(s),
        ModuleValue::Json(text) => serde_json::from_str(&text).map_err(|e| e.to_string())?,
        ModuleValue::Bytes(bytes) => json!({ "bytes": bytes.len() }),
    })
}

fn argument(value: &Value) -> ModuleArg {
    match value {
        Value::Null => ModuleArg::Undefined,
        Value::Bool(b) => ModuleArg::Bool(*b),
        Value::Number(n) => ModuleArg::Number(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => ModuleArg::String(s.clone()),
        other => ModuleArg::Json(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_calls_and_reports_errors() {
        register_module(ModuleSpec {
            name: MODULE.to_string(),
            sources: vec!["globalThis.t = {add: (a, b) => a + b.n, bad: () => { throw new Error('no') }}"
                .to_string()],
            chunks: Default::default(),
            limits: ModuleLimits::default(),
            kernel_extensions: Vec::new(),
        })
        .unwrap();
        assert_eq!(call(r#"{"call": "t.add", "args": [1, {"n": 2}]}"#), Ok(json!(3.0)));
        assert!(call(r#"{"call": "t.bad"}"#).unwrap_err().contains("no"));
        assert!(call("{}").unwrap_err().contains("'call' is missing"));
        assert!(load_kernels("x=/nowhere.so,a,b,c").unwrap_err().contains("/nowhere.so"));
        assert!(load_kernels("x").is_err());
    }
}

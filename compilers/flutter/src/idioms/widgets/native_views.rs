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

//! Native view package calls, lowered as the package's manifest says
//! (`dialects.flutter`, native_views/README.md §8.4): named constructors map
//! their arguments to props (`constructors`), literal arguments of some props
//! lower as strings (`literal_strings`), and omitted arguments get defaults
//! (`default_args`). Nothing here names a package.

use super::{Arg, Call, Ex, Lowered};
use aether_native_view_registry::BuiltinPackage;
use serde_json::{Map, Value};

/// The registry's name for this dialect.
pub(super) const DIALECT: &str = "flutter";

/// Lowers `call`, a call of `pkg`'s component.
pub(super) fn native_view(call: &Call, pkg: &BuiltinPackage) -> Lowered {
    let Some(dialect) = pkg.dialect(DIALECT) else { return Lowered::Keep };
    match call.ctor.as_deref() {
        Some(ctor) => constructor(call, pkg.component(), ctor, dialect),
        None => plain_call(call, pkg.component(), dialect),
    }
}

/// `Lottie.network(url, animate: false)` -> `Lottie(url: url, playbackState: 'paused')`.
fn constructor(call: &Call, component: &str, ctor: &str, dialect: &Map<String, Value>) -> Lowered {
    let Some(ctors) = dialect.get("constructors").and_then(Value::as_object) else {
        return Lowered::Keep;
    };
    let Some(spec) = ctors.get(ctor).and_then(|c| c.get("args")).and_then(Value::as_array) else {
        let known: Vec<String> = ctors.keys().map(|k| format!("`{component}.{k}`")).collect();
        return Lowered::unsupported(format!(
            "`{component}.{ctor}` cannot be lowered; use {}",
            known.join(" or ")
        ));
    };
    let mut args = Vec::new();
    for entry in spec {
        let Some(to) = entry.get("to").and_then(Value::as_str) else { continue };
        let source: Option<&Ex> = match entry.get("from") {
            Some(Value::Number(n)) => n
                .as_u64()
                .and_then(|i| call.args.iter().filter(|a| a.name.is_none()).nth(i as usize))
                .map(|a| &a.value),
            Some(Value::String(name)) => call.named(name),
            _ => None,
        };
        let values = entry.get("values").and_then(Value::as_object);
        let otherwise = entry.get("otherwise").and_then(Value::as_str);
        if values.is_none() && otherwise.is_none() {
            let Some(source) = source else {
                if matches!(entry.get("from"), Some(Value::Number(_))) {
                    return Lowered::unsupported(format!(
                        "`{component}.{ctor}(...)` needs its `{to}` argument"
                    ));
                }
                continue;
            };
            let value = if entry.get("arrow_body").and_then(Value::as_bool) == Some(true) {
                let Some(body) = source.arrow_body() else { continue };
                body.text().to_string()
            } else {
                source.text().to_string()
            };
            args.push(Arg::named(to, value));
            continue;
        }
        let mapped = source
            .and_then(|s| values.and_then(|v| v.get(s.text())).and_then(Value::as_str))
            .or(otherwise);
        if let Some(value) = mapped {
            args.push(Arg::named(to, value));
        }
    }
    Lowered::Replace(Call::new(component, args).render())
}

/// `NativeMapView(zoom: 12)` -> `NativeMapView(zoom: '12', width: '100%', height: '100%')`.
fn plain_call(call: &Call, component: &str, dialect: &Map<String, Value>) -> Lowered {
    let literal_strings: Vec<&str> = dialect
        .get("literal_strings")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mut changed = false;
    let mut args: Vec<Arg> = call
        .args
        .iter()
        .map(|a| match a.name.as_deref() {
            Some(n) if literal_strings.contains(&n) && is_bare_literal(a.value.text()) => {
                changed = true;
                Arg::named(n, format!("'{}'", a.value.text().trim()))
            }
            _ => a.clone(),
        })
        .collect();
    if let Some(defaults) = dialect.get("default_args").and_then(Value::as_object) {
        let mut at =
            args.iter().position(|a| a.name.as_deref() == Some("fallback")).unwrap_or(args.len());
        for (name, value) in defaults {
            let Some(value) = value.as_str() else { continue };
            if call.named(name).is_some() {
                continue;
            }
            args.insert(at, Arg::named(name, value));
            at += 1;
            changed = true;
        }
    }
    if !changed {
        return Lowered::Keep;
    }
    Lowered::Replace(Call::new(component, args).render())
}

/// A number or boolean literal (`12`, `-122.1`, `true`).
fn is_bare_literal(text: &str) -> bool {
    let t = text.trim();
    let digits = t.strip_prefix('-').unwrap_or(t);
    matches!(t, "true" | "false")
        || (digits.starts_with(|c: char| c.is_ascii_digit() || c == '.')
            && digits.parse::<f64>().is_ok())
}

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

//! CEL built-in function, operator, and method evaluation (`AstEvaluator::eval_call`).

use super::*;

impl AstEvaluator {
    pub(crate) fn eval_call(
        &mut self,
        node: crate::ProtoCallView<'_>,
    ) -> Result<EvaluatedValue, String> {
        let function =
            node.function().to_str().map_err(|_| "Invalid UTF-8 in function name".to_string())?;
        let args = node.args();
        let arg_view = |idx: usize| {
            args.get(idx).ok_or_else(|| format!("Missing argument {} for '{}'", idx, function))
        };
        let target_val =
            if node.has_target() { Some(self.evaluate_view(node.target())?) } else { None };

        match function {
            // A state read whose key is computed at runtime (a key held in
            // model data). Resolves like an identifier
            // of that name; an empty key reads null.
            "stateValue" => {
                if args.len() != 1 {
                    return Err("stateValue requires exactly 1 argument".to_string());
                }
                let key = match self.evaluate_view(arg_view(0)?)? {
                    EvaluatedValue::Null => return Ok(EvaluatedValue::Null),
                    v => v.to_state_string(),
                };
                if key.is_empty() {
                    return Ok(EvaluatedValue::Null);
                }
                self.resolve_identifier_name(&key)
            }
            // Unary operators
            "!" | "!_" => {
                if args.len() != 1 {
                    return Err("Unary operator '!' requires exactly 1 argument".to_string());
                }
                let arg = self.evaluate_view(arg_view(0)?)?;
                Ok(EvaluatedValue::Boolean(!arg.is_truthy()))
            }
            "-_" | "neg" => {
                if args.len() != 1 {
                    return Err("Unary negation requires exactly 1 argument".to_string());
                }
                let arg = self.evaluate_view(arg_view(0)?)?;
                Ok(EvaluatedValue::Number(-arg.to_number()))
            }

            // Binary arithmetic operators
            "+" | "_+_" => {
                if args.len() != 2 {
                    return Err("Operator '+' requires exactly 2 arguments".to_string());
                }
                let left = self.evaluate_view(arg_view(0)?)?;
                let right = self.evaluate_view(arg_view(1)?)?;
                self.add_values(left, right)
            }
            "-" | "_-_" => {
                if args.len() != 2 {
                    return Err("Operator '-' requires exactly 2 arguments".to_string());
                }
                let left = self.evaluate_view(arg_view(0)?)?;
                let right = self.evaluate_view(arg_view(1)?)?;
                self.sub_values(left, right)
            }
            "*" | "_*_" => {
                if args.len() != 2 {
                    return Err("Operator '*' requires exactly 2 arguments".to_string());
                }
                let left = self.evaluate_view(arg_view(0)?)?;
                let right = self.evaluate_view(arg_view(1)?)?;
                self.mul_values(left, right)
            }
            "/" | "_/_" => {
                if args.len() != 2 {
                    return Err("Operator '/' requires exactly 2 arguments".to_string());
                }
                let left = self.evaluate_view(arg_view(0)?)?;
                let right = self.evaluate_view(arg_view(1)?)?;
                self.div_values(left, right)
            }
            "%" | "_%_" => {
                if args.len() != 2 {
                    return Err("Operator '%' requires exactly 2 arguments".to_string());
                }
                let left = self.evaluate_view(arg_view(0)?)?;
                let right = self.evaluate_view(arg_view(1)?)?;
                Ok(EvaluatedValue::Number(left.to_number() % right.to_number()))
            }

            // Comparison operators
            "==" | "_==_" => {
                if args.len() != 2 {
                    return Err("Operator '==' requires exactly 2 arguments".to_string());
                }
                let a0 = arg_view(0)?;
                let a1 = arg_view(1)?;
                if let Some(eq) = self.eval_platform_comparison(a0, a1) {
                    return Ok(EvaluatedValue::Boolean(eq));
                }
                let left = self.evaluate_view(a0)?;
                let right = self.evaluate_view(a1)?;
                Ok(EvaluatedValue::Boolean(self.compare_equal(&left, &right)))
            }
            "!=" | "_!=_" => {
                if args.len() != 2 {
                    return Err("Operator '!=' requires exactly 2 arguments".to_string());
                }
                let a0 = arg_view(0)?;
                let a1 = arg_view(1)?;
                if let Some(eq) = self.eval_platform_comparison(a0, a1) {
                    return Ok(EvaluatedValue::Boolean(!eq));
                }
                let left = self.evaluate_view(a0)?;
                let right = self.evaluate_view(a1)?;
                Ok(EvaluatedValue::Boolean(!self.compare_equal(&left, &right)))
            }
            "<" | "__<_" | "_<_" => {
                if args.len() != 2 {
                    return Err("Operator '<' requires exactly 2 arguments".to_string());
                }
                let left = self.evaluate_view(arg_view(0)?)?;
                let right = self.evaluate_view(arg_view(1)?)?;
                Ok(EvaluatedValue::Boolean(self.compare_less(&left, &right)?))
            }
            ">" | "_>_" => {
                if args.len() != 2 {
                    return Err("Operator '>' requires exactly 2 arguments".to_string());
                }
                let left = self.evaluate_view(arg_view(0)?)?;
                let right = self.evaluate_view(arg_view(1)?)?;
                Ok(EvaluatedValue::Boolean(self.compare_less(&right, &left)?))
            }
            "<=" | "_<=_" => {
                if args.len() != 2 {
                    return Err("Operator '<=' requires exactly 2 arguments".to_string());
                }
                let left = self.evaluate_view(arg_view(0)?)?;
                let right = self.evaluate_view(arg_view(1)?)?;
                Ok(EvaluatedValue::Boolean(self.compare_less_equal(&left, &right)))
            }
            ">=" | "_>=_" => {
                if args.len() != 2 {
                    return Err("Operator '>=' requires exactly 2 arguments".to_string());
                }
                let left = self.evaluate_view(arg_view(0)?)?;
                let right = self.evaluate_view(arg_view(1)?)?;
                Ok(EvaluatedValue::Boolean(self.compare_less_equal(&right, &left)))
            }

            // Logical operators
            "&&" | "_&&_" => {
                if args.len() != 2 {
                    return Err("Operator '&&' requires exactly 2 arguments".to_string());
                }
                let left = self.evaluate_view(arg_view(0)?)?;
                if !left.is_truthy() {
                    Ok(left)
                } else {
                    self.evaluate_view(arg_view(1)?)
                }
            }
            "||" | "_||_" => {
                if args.len() != 2 {
                    return Err("Operator '||' requires exactly 2 arguments".to_string());
                }
                let left = self.evaluate_view(arg_view(0)?)?;
                if left.is_truthy() {
                    Ok(left)
                } else {
                    self.evaluate_view(arg_view(1)?)
                }
            }

            "??" => {
                if args.len() != 2 {
                    return Err("Operator '??' requires exactly 2 arguments".to_string());
                }
                let left = self.evaluate_view(arg_view(0)?)?;
                if matches!(left, EvaluatedValue::Null) {
                    self.evaluate_view(arg_view(1)?)
                } else {
                    Ok(left)
                }
            }

            // Ternary / Conditional operator
            "_?_:_" | "conditional" => {
                if args.len() != 3 {
                    return Err("Ternary operator requires exactly 3 arguments".to_string());
                }
                let test_val = self.evaluate_view(arg_view(0)?)?;
                if test_val.is_truthy() {
                    self.evaluate_view(arg_view(1)?)
                } else {
                    self.evaluate_view(arg_view(2)?)
                }
            }

            // Indexing and length
            "_[_]" | "index" => {
                if args.len() != 2 {
                    return Err("Indexing requires exactly 2 arguments".to_string());
                }
                let target = self.evaluate_view(arg_view(0)?)?;
                let key = self.evaluate_view(arg_view(1)?)?;
                Ok(index_value(&target, &key))
            }
            "size" | "length" => {
                let target = if let Some(target) = target_val {
                    target
                } else {
                    self.evaluate_view(args.get(0).ok_or("Missing argument for size")?)?
                };
                // UTF-16 units for text, as `.length` counts them; anything
                // without a length, null included, is 0 -- the web reads
                // `(x)?.length ?? 0`.
                let n = match &target {
                    EvaluatedValue::String(s) => s.encode_utf16().count(),
                    EvaluatedValue::Array(items) => items.len(),
                    _ => 0,
                };
                Ok(EvaluatedValue::Number(n as f64))
            }

            // The conversions
            "Number" => {
                let value = match args.get(0) {
                    Some(arg) => self.evaluate_view(arg)?.to_number(),
                    None => 0.0,
                };
                Ok(EvaluatedValue::Number(value))
            }
            "String" => {
                let value = match args.get(0) {
                    Some(arg) => self.evaluate_view(arg)?.coerce_to_string(),
                    None => String::new(),
                };
                Ok(EvaluatedValue::String(value))
            }
            // `JSON.stringify(x)`; map keys sorted (the store keeps maps unordered).
            "jsonStringify" => {
                let value = match args.get(0) {
                    Some(arg) => self.evaluate_view(arg)?.to_json_value().to_string(),
                    None => "null".to_string(),
                };
                Ok(EvaluatedValue::String(value))
            }
            "Boolean" => {
                let value = match args.get(0) {
                    Some(arg) => self.evaluate_view(arg)?.is_truthy(),
                    None => false,
                };
                Ok(EvaluatedValue::Boolean(value))
            }
            "parseFloat" => {
                let value = match args.get(0) {
                    Some(arg) => {
                        let s = self.evaluate_view(arg)?.coerce_to_string();
                        js_parse_float(&s)
                    }
                    None => f64::NAN,
                };
                Ok(EvaluatedValue::Number(value))
            }
            "parseInt" => {
                let value = match args.get(0) {
                    Some(arg) => {
                        let s = self.evaluate_view(arg)?.coerce_to_string();
                        let radix = match args.get(1) {
                            Some(r_arg) => match self.evaluate_view(r_arg)? {
                                EvaluatedValue::Null => None,
                                other => Some(other.to_number()),
                            },
                            None => None,
                        };
                        aether_common::number_format::js_parse_int(&s, radix)
                    }
                    None => f64::NAN,
                };
                Ok(EvaluatedValue::Number(value))
            }
            "isArray" => {
                let value = match args.get(0) {
                    Some(arg) => matches!(self.evaluate_view(arg)?, EvaluatedValue::Array(_)),
                    None => false,
                };
                Ok(EvaluatedValue::Boolean(value))
            }

            // Builtin URI functions
            "encodeURIComponent" => {
                if args.len() != 1 {
                    return Err("encodeURIComponent requires exactly 1 argument".to_string());
                }
                let arg = self.evaluate_view(arg_view(0)?)?;
                let raw_str = arg.coerce_to_string();
                Ok(EvaluatedValue::String(encode_uri_component(&raw_str)))
            }

            // Standard CEL String Built-ins
            "toLowerCase" | "lowercase" => {
                let str_val = if let Some(target) = target_val {
                    target
                } else {
                    let first = args.get(0).ok_or("Missing argument for toLowerCase")?;
                    self.evaluate_view(first)?
                };
                Ok(EvaluatedValue::String(str_val.coerce_to_string().to_lowercase()))
            }
            "toUpperCase" | "uppercase" => {
                let str_val = if let Some(target) = target_val {
                    target
                } else {
                    let first = args.get(0).ok_or("Missing argument for toUpperCase")?;
                    self.evaluate_view(first)?
                };
                Ok(EvaluatedValue::String(str_val.coerce_to_string().to_uppercase()))
            }
            "trim" => {
                let str_val = if let Some(target) = target_val {
                    target
                } else {
                    let first = args.get(0).ok_or("Missing argument for trim")?;
                    self.evaluate_view(first)?
                };
                Ok(EvaluatedValue::String(str_val.coerce_to_string().trim().to_string()))
            }
            "includes" | "contains" => {
                let (hay, needle) = if let Some(target) = target_val {
                    let n = self.evaluate_view(
                        args.get(0).ok_or("Missing needle argument for includes")?,
                    )?;
                    (target, n)
                } else {
                    let h = self.evaluate_view(
                        args.get(0).ok_or("Missing haystack argument for includes")?,
                    )?;
                    let n = self.evaluate_view(
                        args.get(1).ok_or("Missing needle argument for includes")?,
                    )?;
                    (h, n)
                };
                // A list holds an element (`Array.prototype.includes`,
                // SameValueZero); text holds a substring.
                let found = match &hay {
                    EvaluatedValue::Array(items) => {
                        items.iter().any(|item| same_value_zero(item, &needle))
                    }
                    other => other.coerce_to_string().contains(&needle.coerce_to_string()),
                };
                Ok(EvaluatedValue::Boolean(found))
            }
            "startsWith" => {
                let (hay, prefix) = if let Some(target) = target_val {
                    let p = self.evaluate_view(
                        args.get(0).ok_or("Missing prefix argument for startsWith")?,
                    )?;
                    (target.coerce_to_string(), p.coerce_to_string())
                } else {
                    let h = self.evaluate_view(
                        args.get(0).ok_or("Missing haystack argument for startsWith")?,
                    )?;
                    let p = self.evaluate_view(
                        args.get(1).ok_or("Missing prefix argument for startsWith")?,
                    )?;
                    (h.coerce_to_string(), p.coerce_to_string())
                };
                Ok(EvaluatedValue::Boolean(hay.starts_with(&prefix)))
            }
            "endsWith" => {
                let (hay, suffix) = if let Some(target) = target_val {
                    let s = self.evaluate_view(
                        args.get(0).ok_or("Missing suffix argument for endsWith")?,
                    )?;
                    (target.coerce_to_string(), s.coerce_to_string())
                } else {
                    let h = self.evaluate_view(
                        args.get(0).ok_or("Missing haystack argument for endsWith")?,
                    )?;
                    let s = self.evaluate_view(
                        args.get(1).ok_or("Missing suffix argument for endsWith")?,
                    )?;
                    (h.coerce_to_string(), s.coerce_to_string())
                };
                Ok(EvaluatedValue::Boolean(hay.ends_with(&suffix)))
            }
            "replace" => {
                let (hay, from, to) = if let Some(target) = target_val {
                    let f = self
                        .evaluate_view(args.get(0).ok_or("Missing from argument for replace")?)?;
                    let t =
                        self.evaluate_view(args.get(1).ok_or("Missing to argument for replace")?)?;
                    (target.coerce_to_string(), f.coerce_to_string(), t.coerce_to_string())
                } else {
                    let h = self.evaluate_view(
                        args.get(0).ok_or("Missing haystack argument for replace")?,
                    )?;
                    let f = self
                        .evaluate_view(args.get(1).ok_or("Missing from argument for replace")?)?;
                    let t =
                        self.evaluate_view(args.get(2).ok_or("Missing to argument for replace")?)?;
                    (h.coerce_to_string(), f.coerce_to_string(), t.coerce_to_string())
                };
                Ok(EvaluatedValue::String(hay.replacen(&from, &to, 1)))
            }
            "replaceAll" => {
                let (hay, from, to) = if let Some(target) = target_val {
                    let f = self.evaluate_view(
                        args.get(0).ok_or("Missing from argument for replaceAll")?,
                    )?;
                    let t = self
                        .evaluate_view(args.get(1).ok_or("Missing to argument for replaceAll")?)?;
                    (target.coerce_to_string(), f.coerce_to_string(), t.coerce_to_string())
                } else {
                    let h = self.evaluate_view(
                        args.get(0).ok_or("Missing haystack argument for replaceAll")?,
                    )?;
                    let f = self.evaluate_view(
                        args.get(1).ok_or("Missing from argument for replaceAll")?,
                    )?;
                    let t = self
                        .evaluate_view(args.get(2).ok_or("Missing to argument for replaceAll")?)?;
                    (h.coerce_to_string(), f.coerce_to_string(), t.coerce_to_string())
                };
                Ok(EvaluatedValue::String(hay.replace(&from, &to)))
            }
            "replaceRegex" => {
                let (text, pattern, replacement) = if let Some(target) = target_val {
                    let p = self.evaluate_view(
                        args.get(0).ok_or("Missing pattern argument for replaceRegex")?,
                    )?;
                    let r = self.evaluate_view(
                        args.get(1).ok_or("Missing replacement argument for replaceRegex")?,
                    )?;
                    (target.coerce_to_string(), p.coerce_to_string(), r.coerce_to_string())
                } else {
                    let t = self.evaluate_view(
                        args.get(0).ok_or("Missing text argument for replaceRegex")?,
                    )?;
                    let p = self.evaluate_view(
                        args.get(1).ok_or("Missing pattern argument for replaceRegex")?,
                    )?;
                    let r = self.evaluate_view(
                        args.get(2).ok_or("Missing replacement argument for replaceRegex")?,
                    )?;
                    (t.coerce_to_string(), p.coerce_to_string(), r.coerce_to_string())
                };
                if pattern.chars().count() > crate::constants::SECURITY_REGEX_MAX_PATTERN_CHARS {
                    return Err(format!(
                        "Regex pattern exceeds {} characters",
                        crate::constants::SECURITY_REGEX_MAX_PATTERN_CHARS
                    ));
                }
                if text.len() > crate::constants::SECURITY_REGEX_MAX_HAYSTACK_BYTES {
                    return Err(format!(
                        "Regex input exceeds {} bytes",
                        crate::constants::SECURITY_REGEX_MAX_HAYSTACK_BYTES
                    ));
                }
                if let Some(cached) = COMPILED_REGEX_CACHE
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(&pattern)
                    .cloned()
                {
                    return Ok(EvaluatedValue::String(
                        cached
                            .replace_all(&text, crate::regex::NoExpand(&replacement))
                            .into_owned(),
                    ));
                }
                let re = crate::regex::RegexBuilder::new(&pattern)
                    .size_limit(crate::constants::SECURITY_REGEX_SIZE_LIMIT_BYTES)
                    .nest_limit(crate::constants::SECURITY_REGEX_NEST_LIMIT)
                    .build()
                    .map_err(|e| format!("Invalid regex: {}", e))?;
                let replaced =
                    re.replace_all(&text, crate::regex::NoExpand(&replacement)).into_owned();
                let mut cache = COMPILED_REGEX_CACHE.write().unwrap_or_else(|e| e.into_inner());
                if cache.len() >= crate::constants::SECURITY_REGEX_CACHE_ENTRIES {
                    cache.clear();
                }
                cache.insert(pattern, re);
                Ok(EvaluatedValue::String(replaced))
            }
            "matches" => {
                let (text, pattern) = if let Some(target) = target_val {
                    let p = self.evaluate_view(
                        args.get(0).ok_or("Missing pattern argument for matches")?,
                    )?;
                    (target.coerce_to_string(), p.coerce_to_string())
                } else {
                    let t = self
                        .evaluate_view(args.get(0).ok_or("Missing text argument for matches")?)?;
                    let p = self.evaluate_view(
                        args.get(1).ok_or("Missing pattern argument for matches")?,
                    )?;
                    (t.coerce_to_string(), p.coerce_to_string())
                };
                // Both the pattern and the haystack can come from a layout or
                // from state, so both are bounded before the engine sees them.
                if pattern.chars().count() > crate::constants::SECURITY_REGEX_MAX_PATTERN_CHARS {
                    return Err(format!(
                        "Regex pattern exceeds {} characters",
                        crate::constants::SECURITY_REGEX_MAX_PATTERN_CHARS
                    ));
                }
                if text.len() > crate::constants::SECURITY_REGEX_MAX_HAYSTACK_BYTES {
                    return Err(format!(
                        "Regex input exceeds {} bytes",
                        crate::constants::SECURITY_REGEX_MAX_HAYSTACK_BYTES
                    ));
                }
                if let Some(cached) = COMPILED_REGEX_CACHE
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(&pattern)
                    .cloned()
                {
                    return Ok(EvaluatedValue::Boolean(cached.is_match(&text)));
                }
                let re = crate::regex::RegexBuilder::new(&pattern)
                    .size_limit(crate::constants::SECURITY_REGEX_SIZE_LIMIT_BYTES)
                    .nest_limit(crate::constants::SECURITY_REGEX_NEST_LIMIT)
                    .build()
                    .map_err(|e| format!("Invalid regex: {}", e))?;
                let matched = re.is_match(&text);
                let mut cache = COMPILED_REGEX_CACHE.write().unwrap_or_else(|e| e.into_inner());
                if cache.len() >= crate::constants::SECURITY_REGEX_CACHE_ENTRIES {
                    cache.clear();
                }
                cache.insert(pattern, re);
                Ok(EvaluatedValue::Boolean(matched))
            }

            // Standard CEL Math Built-ins
            "min" | "max" => {
                // `Math.min(...xs)` arrives as the one list argument;
                // `Math.min(a, b)` as two numbers.
                let mut values = Vec::new();
                for arg in args {
                    match self.evaluate_view(arg)? {
                        EvaluatedValue::Array(items) => {
                            values.extend(items.iter().map(EvaluatedValue::to_number))
                        }
                        other => values.push(other.to_number()),
                    }
                }
                Ok(EvaluatedValue::Number(js_extremum(&values, function == "min")))
            }
            "clamp" => {
                let val = self
                    .evaluate_view(args.get(0).ok_or("Missing 1st argument for clamp")?)?
                    .to_number();
                let min = self
                    .evaluate_view(args.get(1).ok_or("Missing 2nd argument for clamp")?)?
                    .to_number();
                let max = self
                    .evaluate_view(args.get(2).ok_or("Missing 3rd argument for clamp")?)?
                    .to_number();
                Ok(EvaluatedValue::Number(val.clamp(min, max)))
            }
            "lerp" => {
                let a = self
                    .evaluate_view(args.get(0).ok_or("Missing 1st argument for lerp")?)?
                    .to_number();
                let b = self
                    .evaluate_view(args.get(1).ok_or("Missing 2nd argument for lerp")?)?
                    .to_number();
                let t = self
                    .evaluate_view(args.get(2).ok_or("Missing 3rd argument for lerp")?)?
                    .to_number();
                Ok(EvaluatedValue::Number(a + (b - a) * t))
            }
            "smoothstep" => {
                let edge0 = self
                    .evaluate_view(args.get(0).ok_or("Missing 1st argument for smoothstep")?)?
                    .to_number();
                let edge1 = self
                    .evaluate_view(args.get(1).ok_or("Missing 2nd argument for smoothstep")?)?
                    .to_number();
                let x = self
                    .evaluate_view(args.get(2).ok_or("Missing 3rd argument for smoothstep")?)?
                    .to_number();
                let span = edge1 - edge0;
                let t = if span.abs() < 1e-12 { 0.0 } else { ((x - edge0) / span).clamp(0.0, 1.0) };
                Ok(EvaluatedValue::Number(t * t * (3.0 - 2.0 * t)))
            }
            "degToRad" => {
                let deg = self
                    .evaluate_view(args.get(0).ok_or("Missing argument for degToRad")?)?
                    .to_number();
                Ok(EvaluatedValue::Number(deg.to_radians()))
            }
            "radToDeg" => {
                let rad = self
                    .evaluate_view(args.get(0).ok_or("Missing argument for radToDeg")?)?
                    .to_number();
                Ok(EvaluatedValue::Number(rad.to_degrees()))
            }
            "round" => {
                let val = self
                    .evaluate_view(args.get(0).ok_or("Missing argument for round")?)?
                    .to_number();
                Ok(EvaluatedValue::Number(js_round(val)))
            }
            "floor" => {
                let val = self
                    .evaluate_view(args.get(0).ok_or("Missing argument for floor")?)?
                    .to_number();
                Ok(EvaluatedValue::Number(val.floor()))
            }
            "ceil" => {
                let val = self
                    .evaluate_view(args.get(0).ok_or("Missing argument for ceil")?)?
                    .to_number();
                Ok(EvaluatedValue::Number(val.ceil()))
            }
            "abs" => {
                let val =
                    self.evaluate_view(args.get(0).ok_or("Missing argument for abs")?)?.to_number();
                Ok(EvaluatedValue::Number(val.abs()))
            }
            "trunc" => {
                let val = self
                    .evaluate_view(args.get(0).ok_or("Missing argument for trunc")?)?
                    .to_number();
                Ok(EvaluatedValue::Number(val.trunc()))
            }
            "sign" => {
                let val = self
                    .evaluate_view(args.get(0).ok_or("Missing argument for sign")?)?
                    .to_number();
                // `NaN` and the zeros pass through, as in `Math.sign`.
                let sign = if val > 0.0 {
                    1.0
                } else if val < 0.0 {
                    -1.0
                } else {
                    val
                };
                Ok(EvaluatedValue::Number(sign))
            }
            "sqrt" => {
                let val = self
                    .evaluate_view(args.get(0).ok_or("Missing argument for sqrt")?)?
                    .to_number();
                Ok(EvaluatedValue::Number(val.sqrt()))
            }
            "cbrt" => {
                let val = self
                    .evaluate_view(args.get(0).ok_or("Missing argument for cbrt")?)?
                    .to_number();
                Ok(EvaluatedValue::Number(val.cbrt()))
            }
            // `Math.fround`: the nearest float32, as JS reads a proto `float`
            // field (used by compiled controllers that write float32 state).
            "fround" => {
                let val = self
                    .evaluate_view(args.get(0).ok_or("Missing argument for fround")?)?
                    .to_number();
                Ok(EvaluatedValue::Number(f64::from(val as f32)))
            }
            "pow" => {
                let base = self
                    .evaluate_view(args.get(0).ok_or("Missing 1st argument for pow")?)?
                    .to_number();
                let exp = self
                    .evaluate_view(args.get(1).ok_or("Missing 2nd argument for pow")?)?
                    .to_number();
                Ok(EvaluatedValue::Number(base.powf(exp)))
            }
            "hypot" => {
                // Variadic, as `Math.hypot` is.
                let mut sum = 0.0;
                for arg in args {
                    let v = self.evaluate_view(arg)?.to_number();
                    sum += v * v;
                }
                Ok(EvaluatedValue::Number(sum.sqrt()))
            }
            "sin" => {
                let val =
                    self.evaluate_view(args.get(0).ok_or("Missing argument for sin")?)?.to_number();
                Ok(EvaluatedValue::Number(val.sin()))
            }
            "cos" => {
                let val =
                    self.evaluate_view(args.get(0).ok_or("Missing argument for cos")?)?.to_number();
                Ok(EvaluatedValue::Number(val.cos()))
            }
            "tan" => {
                let val =
                    self.evaluate_view(args.get(0).ok_or("Missing argument for tan")?)?.to_number();
                Ok(EvaluatedValue::Number(val.tan()))
            }
            "asin" => {
                let val = self
                    .evaluate_view(args.get(0).ok_or("Missing argument for asin")?)?
                    .to_number();
                Ok(EvaluatedValue::Number(val.asin()))
            }
            "acos" => {
                let val = self
                    .evaluate_view(args.get(0).ok_or("Missing argument for acos")?)?
                    .to_number();
                Ok(EvaluatedValue::Number(val.acos()))
            }
            "atan" => {
                let val = self
                    .evaluate_view(args.get(0).ok_or("Missing argument for atan")?)?
                    .to_number();
                Ok(EvaluatedValue::Number(val.atan()))
            }
            "atan2" => {
                let y = self
                    .evaluate_view(args.get(0).ok_or("Missing 1st argument for atan2")?)?
                    .to_number();
                let x = self
                    .evaluate_view(args.get(1).ok_or("Missing 2nd argument for atan2")?)?
                    .to_number();
                Ok(EvaluatedValue::Number(y.atan2(x)))
            }
            "log" | "ln" => {
                let val =
                    self.evaluate_view(args.get(0).ok_or("Missing argument for log")?)?.to_number();
                Ok(EvaluatedValue::Number(val.ln()))
            }
            "log10" => {
                let val = self
                    .evaluate_view(args.get(0).ok_or("Missing argument for log10")?)?
                    .to_number();
                Ok(EvaluatedValue::Number(val.log10()))
            }
            "log2" => {
                let val = self
                    .evaluate_view(args.get(0).ok_or("Missing argument for log2")?)?
                    .to_number();
                Ok(EvaluatedValue::Number(val.log2()))
            }
            "exp" => {
                let val =
                    self.evaluate_view(args.get(0).ok_or("Missing argument for exp")?)?.to_number();
                Ok(EvaluatedValue::Number(val.exp()))
            }

            // Date and Time CEL Built-ins
            "now" => {
                let now_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as f64)
                    .unwrap_or(0.0);
                Ok(EvaluatedValue::Number(now_ms))
            }
            "parseDate" | "parse_date" => {
                let date_val =
                    self.evaluate_view(args.get(0).ok_or("Missing argument for parseDate")?)?;
                // What is not a date is `NaN`, as `Date.parse` says.
                let epoch_ms = match date_val {
                    EvaluatedValue::String(s) => parse_iso_date_to_epoch_ms(&s)
                        .or_else(|| s.parse::<i64>().ok())
                        .map_or(f64::NAN, |ms| ms as f64),
                    EvaluatedValue::Number(n) => n,
                    _ => f64::NAN,
                };
                Ok(EvaluatedValue::Number(epoch_ms))
            }
            "date" | "makeDate" => {
                // `Date.UTC`: the year and month, then the date (default 1),
                // hours, minutes, seconds and milliseconds (default 0).
                if args.is_empty() {
                    return Err("Missing year for date".to_string());
                }
                let mut fields = [f64::NAN, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
                for (i, slot) in fields.iter_mut().enumerate().take(args.len().min(7)) {
                    *slot = self.evaluate_view(arg_view(i)?)?.to_number();
                }
                Ok(EvaluatedValue::Number(js_date_utc(fields)))
            }

            // Date Component Getters
            "getFullYear" | "getUTCFullYear" | "getMonth" | "getUTCMonth" | "getDate"
            | "getUTCDate" | "getDayOfMonth" | "getDay" | "getUTCDay" | "getDayOfWeek"
            | "getHours" | "getUTCHours" | "getMinutes" | "getUTCMinutes" | "getSeconds"
            | "getUTCSeconds" | "getMilliseconds" | "getUTCMilliseconds" => {
                let ts_val = if let Some(ref target) = target_val {
                    target.clone()
                } else if !args.is_empty() {
                    self.evaluate_view(arg_view(0)?)?
                } else {
                    EvaluatedValue::Null
                };

                let ts_millis = match ts_val {
                    EvaluatedValue::Number(n) => n,
                    EvaluatedValue::String(ref s) => {
                        if let Ok(n) = s.parse::<i64>() {
                            n as f64
                        } else {
                            parse_iso_date_to_epoch_ms(s).map_or_else(
                                || {
                                    std::time::SystemTime::now()
                                        .duration_since(std::time::UNIX_EPOCH)
                                        .map(|d| d.as_millis() as f64)
                                        .unwrap_or(0.0)
                                },
                                |ms| ms as f64,
                            )
                        }
                    }
                    _ => std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as f64)
                        .unwrap_or(0.0),
                };
                // An invalid time value (`new Date(NaN)`, or one past the
                // clip) has NaN for every field.
                let ts_millis = time_clip(ts_millis);
                if ts_millis.is_nan() {
                    return Ok(EvaluatedValue::Number(f64::NAN));
                }

                let (year, month_idx, day, dow, hours, minutes, seconds, millis) =
                    decompose_epoch_ms(ts_millis as i64);
                match function {
                    "getFullYear" | "getUTCFullYear" => Ok(EvaluatedValue::Number(year as f64)),
                    "getMonth" | "getUTCMonth" => Ok(EvaluatedValue::Number(month_idx as f64)),
                    "getDate" | "getUTCDate" | "getDayOfMonth" => {
                        Ok(EvaluatedValue::Number(day as f64))
                    }
                    "getDay" | "getUTCDay" | "getDayOfWeek" => {
                        Ok(EvaluatedValue::Number(dow as f64))
                    }
                    "getHours" | "getUTCHours" => Ok(EvaluatedValue::Number(hours as f64)),
                    "getMinutes" | "getUTCMinutes" => Ok(EvaluatedValue::Number(minutes as f64)),
                    "getSeconds" | "getUTCSeconds" => Ok(EvaluatedValue::Number(seconds as f64)),
                    "getMilliseconds" | "getUTCMilliseconds" => {
                        Ok(EvaluatedValue::Number(millis as f64))
                    }
                    _ => Ok(EvaluatedValue::Null),
                }
            }
            "formatDateTime" | "format_datetime" => {
                let (ts_val, opt_idx) = if let Some(ref target) = target_val {
                    (target.clone(), 0)
                } else if !args.is_empty() {
                    (self.evaluate_view(arg_view(0)?)?, 1)
                } else {
                    (EvaluatedValue::Null, 1)
                };

                let ts_millis = match ts_val {
                    EvaluatedValue::Number(n) => n as i64,
                    EvaluatedValue::String(ref s) => {
                        if let Ok(n) = s.parse::<i64>() {
                            n
                        } else {
                            parse_iso_date_to_epoch_ms(s).unwrap_or_else(|| {
                                std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .map(|d| d.as_millis() as i64)
                                    .unwrap_or(0)
                            })
                        }
                    }
                    EvaluatedValue::Null => std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as i64)
                        .unwrap_or(0),
                    _ => {
                        return Err(format!(
                            "Invalid timestamp argument for formatDateTime: {:?}",
                            ts_val
                        ))
                    }
                };

                let first_opt = if args.len() > opt_idx {
                    Some(self.evaluate_view(arg_view(opt_idx)?)?.to_json_value())
                } else {
                    None
                };
                let second_opt = if args.len() > opt_idx + 1 {
                    Some(self.evaluate_view(arg_view(opt_idx + 1)?)?.to_json_value())
                } else {
                    None
                };
                let options = aether_common::number_format::DateTimeFormatOptions::from_json_args(
                    first_opt.as_ref(),
                    second_opt.as_ref(),
                );

                let formatted = self.state_store.format_date_time(ts_millis as f64, options);
                Ok(EvaluatedValue::String(formatted))
            }
            "formatNumber" | "format_number" => {
                let (num_val, opt_idx) = if let Some(ref target) = target_val {
                    (target.clone(), 0)
                } else if !args.is_empty() {
                    (self.evaluate_view(arg_view(0)?)?, 1)
                } else {
                    (EvaluatedValue::Number(f64::NAN), 1)
                };

                let num = match num_val {
                    EvaluatedValue::Null => f64::NAN,
                    EvaluatedValue::String(ref s) if s.trim().is_empty() => f64::NAN,
                    other => other.to_number(),
                };

                let first_opt = if args.len() > opt_idx {
                    Some(self.evaluate_view(arg_view(opt_idx)?)?.to_json_value())
                } else {
                    None
                };
                let second_opt = if args.len() > opt_idx + 1 {
                    Some(self.evaluate_view(arg_view(opt_idx + 1)?)?.to_json_value())
                } else {
                    None
                };
                let options = aether_common::number_format::NumberFormatOptions::from_json_args(
                    first_opt.as_ref(),
                    second_opt.as_ref(),
                );

                let formatted = self.state_store.format_number(num, options);
                Ok(EvaluatedValue::String(formatted))
            }
            "parseNumber" | "parse_number" => {
                // parseNumber(text, options?): the inverse of formatNumber. Without
                // options, a strict plain-number parse; with them, the text may carry the
                // locale's separators and the format's affixes. `null` when it does not
                // parse.
                let (text_val, opt_idx) = if let Some(ref target) = target_val {
                    (target.clone(), 0)
                } else if !args.is_empty() {
                    (self.evaluate_view(arg_view(0)?)?, 1)
                } else {
                    (EvaluatedValue::Null, 1)
                };
                let text = match text_val {
                    EvaluatedValue::Number(n) => return Ok(EvaluatedValue::Number(n)),
                    EvaluatedValue::String(s) => s,
                    _ => return Ok(EvaluatedValue::Null),
                };
                let parsed = if args.len() > opt_idx {
                    let raw = self.evaluate_view(arg_view(opt_idx)?)?.to_json_value();
                    let options = aether_common::number_format::NumberFormatOptions::from_json_args(
                        Some(&raw),
                        None,
                    );
                    let percent = options.style.as_deref() == Some("percent");
                    let separators = self.state_store.format_number(
                        1234.5,
                        aether_common::number_format::parse_separator_probe_options(&options),
                    );
                    let affixes = self.state_store.format_number(0.0, options);
                    aether_common::number_format::parse_number_localized(
                        &text,
                        &separators,
                        &affixes,
                        percent,
                    )
                } else {
                    aether_common::number_format::parse_number_strict(&text)
                };
                Ok(parsed.map_or(EvaluatedValue::Null, EvaluatedValue::Number))
            }
            "formatRelativeTime" | "format_relative_time" => {
                // formatRelativeTime(value, unit, options?) / value.formatRelativeTime(unit,
                // options?)
                let (num_val, unit_idx) = if let Some(ref target) = target_val {
                    (target.clone(), 0)
                } else if !args.is_empty() {
                    (self.evaluate_view(arg_view(0)?)?, 1)
                } else {
                    (EvaluatedValue::Number(f64::NAN), 1)
                };
                let num = match num_val {
                    EvaluatedValue::Null => f64::NAN,
                    EvaluatedValue::String(ref s) if s.trim().is_empty() => f64::NAN,
                    other => other.to_number(),
                };
                let unit = if args.len() > unit_idx {
                    match self.evaluate_view(arg_view(unit_idx)?)? {
                        EvaluatedValue::Null => "day".to_string(),
                        other => other.coerce_to_string(),
                    }
                } else {
                    "day".to_string()
                };
                let options = if args.len() > unit_idx + 1 {
                    let raw = self.evaluate_view(arg_view(unit_idx + 1)?)?.to_json_value();
                    aether_common::relative_list_format::RelativeTimeFormatOptions::from_json_value(
                        &raw,
                    )
                } else {
                    Default::default()
                };
                let formatted = self.state_store.format_relative_time(num, &unit, options);
                Ok(EvaluatedValue::String(formatted))
            }
            "formatList" | "format_list" => {
                // formatList(items, options?) / items.formatList(options?)
                let (items_val, opt_idx) = if let Some(ref target) = target_val {
                    (target.clone(), 0)
                } else if !args.is_empty() {
                    (self.evaluate_view(arg_view(0)?)?, 1)
                } else {
                    (EvaluatedValue::Null, 1)
                };
                let items = aether_common::relative_list_format::list_items_from_json(
                    &items_val.to_json_value(),
                );
                let options = if args.len() > opt_idx {
                    let raw = self.evaluate_view(arg_view(opt_idx)?)?.to_json_value();
                    aether_common::relative_list_format::ListFormatOptions::from_json_value(&raw)
                } else {
                    Default::default()
                };
                let formatted = self.state_store.format_list(items, options);
                Ok(EvaluatedValue::String(formatted))
            }
            "toFixed" | "to_fixed" => {
                let (num_val, digits_idx) = if let Some(ref target) = target_val {
                    (target.clone(), 0)
                } else if !args.is_empty() {
                    (self.evaluate_view(arg_view(0)?)?, 1)
                } else {
                    (EvaluatedValue::Number(f64::NAN), 1)
                };

                let num = match num_val {
                    EvaluatedValue::Null => f64::NAN,
                    EvaluatedValue::String(ref s) if s.trim().is_empty() => f64::NAN,
                    other => other.to_number(),
                };

                let digits = if args.len() > digits_idx {
                    match self.evaluate_view(arg_view(digits_idx)?)? {
                        EvaluatedValue::Null => None,
                        other => Some(other.to_number()),
                    }
                } else {
                    None
                };

                let formatted = aether_common::number_format::format_to_fixed(num, digits);
                Ok(EvaluatedValue::String(formatted))
            }
            "toExponential" | "to_exponential" | "toPrecision" | "to_precision" => {
                let (num_val, arg_idx) = if let Some(ref target) = target_val {
                    (target.clone(), 0)
                } else if !args.is_empty() {
                    (self.evaluate_view(arg_view(0)?)?, 1)
                } else {
                    (EvaluatedValue::Number(f64::NAN), 1)
                };

                let num = num_val.to_number();
                let opt_arg = if args.len() > arg_idx {
                    match self.evaluate_view(arg_view(arg_idx)?)? {
                        EvaluatedValue::Null => None,
                        other => Some(other.to_number()),
                    }
                } else {
                    None
                };

                let formatted = if matches!(function, "toExponential" | "to_exponential") {
                    aether_common::number_format::format_to_exponential(num, opt_arg)
                } else {
                    aether_common::number_format::format_to_precision(num, opt_arg)
                };
                Ok(EvaluatedValue::String(formatted))
            }
            "formatMessage" | "format_message" | "formatMessageRuns" | "format_message_runs" => {
                let (key_val, params_idx) = if let Some(ref target) = target_val {
                    (target.clone(), 0)
                } else if !args.is_empty() {
                    (self.evaluate_view(arg_view(0)?)?, 1)
                } else {
                    return Ok(EvaluatedValue::String(String::new()));
                };
                let key = match key_val {
                    EvaluatedValue::Null => String::new(),
                    other => other.coerce_to_string(),
                };
                if key.is_empty() {
                    return Ok(EvaluatedValue::String(String::new()));
                }
                let mut params = std::collections::BTreeMap::new();
                if args.len() > params_idx {
                    match self.evaluate_view(arg_view(params_idx)?)? {
                        EvaluatedValue::Object(map) => {
                            for (k, v) in map {
                                if !matches!(v, EvaluatedValue::Null) {
                                    params.insert(k, v.coerce_to_string());
                                }
                            }
                        }
                        EvaluatedValue::String(default_val) => {
                            params.insert("defaultValue".to_string(), default_val);
                        }
                        _ => {}
                    }
                }
                if matches!(function, "formatMessageRuns" | "format_message_runs") {
                    return Ok(EvaluatedValue::String(
                        self.state_store.format_message_runs(&key, &params),
                    ));
                }
                let formatted = self.state_store.format_message(&key, &params);
                Ok(EvaluatedValue::String(formatted))
            }

            // Slice CEL Built-in for Strings and Arrays
            "slice" => {
                // `xs.slice(start?, end?)`: the receiver on the wire, or the
                // first argument.
                let (target, first) = if let Some(target) = target_val {
                    (target, 0)
                } else {
                    (
                        self.evaluate_view(
                            args.get(0).ok_or("Missing target argument for slice")?,
                        )?,
                        1,
                    )
                };
                let start_idx = match args.get(first) {
                    Some(arg) => self.evaluate_view(arg)?.to_number() as i64,
                    None => 0,
                };
                let end_idx = match args.get(first + 1) {
                    Some(arg) => Some(self.evaluate_view(arg)?.to_number() as i64),
                    None => None,
                };
                match target {
                    EvaluatedValue::String(str_val) => {
                        // UTF-16 positions, as `String.prototype.slice` counts.
                        let units: Vec<u16> = str_val.encode_utf16().collect();
                        let (start, end) = slice_bounds(units.len(), start_idx, end_idx);
                        Ok(EvaluatedValue::String(String::from_utf16_lossy(&units[start..end])))
                    }
                    EvaluatedValue::Array(arr_val) => {
                        let (start, end) = slice_bounds(arr_val.len(), start_idx, end_idx);
                        Ok(EvaluatedValue::Array(arr_val[start..end].to_vec()))
                    }
                    // The web reads `(x)?.slice(...)`: nothing to slice is nothing.
                    EvaluatedValue::Null => Ok(EvaluatedValue::Null),
                    _ => Err(format!("Slice target must be a string or array: {:?}", target)),
                }
            }
            "join" => {
                let (target, first) = if let Some(target) = target_val {
                    (target, 0)
                } else {
                    (self.evaluate_view(args.get(0).ok_or("Missing target argument for join")?)?, 1)
                };
                let sep = match args.get(first) {
                    Some(arg) => match self.evaluate_view(arg)? {
                        EvaluatedValue::Null => ",".to_string(),
                        other => other.coerce_to_string(),
                    },
                    None => ",".to_string(),
                };
                match target {
                    EvaluatedValue::Array(items) => {
                        let parts: Vec<String> = items
                            .iter()
                            .map(|el| match el {
                                EvaluatedValue::Null => String::new(),
                                other => other.coerce_to_string(),
                            })
                            .collect();
                        Ok(EvaluatedValue::String(parts.join(&sep)))
                    }
                    EvaluatedValue::Null => Ok(EvaluatedValue::Null),
                    other => Ok(EvaluatedValue::String(other.coerce_to_string())),
                }
            }
            "split" => {
                let (target, first) = if let Some(target) = target_val {
                    (target, 0)
                } else {
                    (
                        self.evaluate_view(
                            args.get(0).ok_or("Missing target argument for split")?,
                        )?,
                        1,
                    )
                };
                if matches!(target, EvaluatedValue::Null) {
                    return Ok(EvaluatedValue::Null);
                }
                let s = target.coerce_to_string();
                let sep = match args.get(first) {
                    Some(arg) => self.evaluate_view(arg)?.coerce_to_string(),
                    None => String::new(),
                };
                let limit_opt = match args.get(first + 1) {
                    Some(arg) => {
                        let val = self.evaluate_view(arg)?;
                        if matches!(val, EvaluatedValue::Null) {
                            None
                        } else {
                            let n = val.to_number();
                            if n.is_nan() || n <= 0.0 {
                                Some(0usize)
                            } else {
                                Some((n.trunc() as usize).min(10_000))
                            }
                        }
                    }
                    None => None,
                };
                if limit_opt == Some(0) {
                    return Ok(EvaluatedValue::Array(Vec::new()));
                }
                let parts: Vec<EvaluatedValue> = if sep.is_empty() {
                    s.encode_utf16()
                        .map(|u| EvaluatedValue::String(String::from_utf16_lossy(&[u])))
                        .collect()
                } else {
                    s.split(&sep).map(|p| EvaluatedValue::String(p.to_string())).collect()
                };
                let out = match limit_opt {
                    Some(lim) => parts.into_iter().take(lim).collect(),
                    None => parts,
                };
                Ok(EvaluatedValue::Array(out))
            }
            "padStart" | "padEnd" => {
                let (target, first) = if let Some(target) = target_val {
                    (target, 0)
                } else {
                    (self.evaluate_view(args.get(0).ok_or("Missing target argument for pad")?)?, 1)
                };
                if matches!(target, EvaluatedValue::Null) {
                    return Ok(EvaluatedValue::Null);
                }
                let s = target.coerce_to_string();
                let target_len = match args.get(first) {
                    Some(arg) => {
                        let n = self.evaluate_view(arg)?.to_number();
                        if n.is_nan() || n <= 0.0 {
                            0usize
                        } else {
                            (n.trunc() as usize).min(10_000)
                        }
                    }
                    None => 0usize,
                };
                let fill = match args.get(first + 1) {
                    Some(arg) => match self.evaluate_view(arg)? {
                        EvaluatedValue::Null => " ".to_string(),
                        other => other.coerce_to_string(),
                    },
                    None => " ".to_string(),
                };
                let str_units: Vec<u16> = s.encode_utf16().collect();
                let fill_units: Vec<u16> = fill.encode_utf16().collect();
                if target_len <= str_units.len() || fill_units.is_empty() {
                    return Ok(EvaluatedValue::String(s));
                }
                let needed = target_len - str_units.len();
                let pad_units: Vec<u16> = fill_units.into_iter().cycle().take(needed).collect();
                let mut combined = Vec::with_capacity(target_len);
                if function == "padStart" {
                    combined.extend_from_slice(&pad_units);
                    combined.extend_from_slice(&str_units);
                } else {
                    combined.extend_from_slice(&str_units);
                    combined.extend_from_slice(&pad_units);
                }
                Ok(EvaluatedValue::String(String::from_utf16_lossy(&combined)))
            }
            "repeat" => {
                let (target, first) = if let Some(target) = target_val {
                    (target, 0)
                } else {
                    (
                        self.evaluate_view(
                            args.get(0).ok_or("Missing target argument for repeat")?,
                        )?,
                        1,
                    )
                };
                if matches!(target, EvaluatedValue::Null) {
                    return Ok(EvaluatedValue::Null);
                }
                let s = target.coerce_to_string();
                let count = match args.get(first) {
                    Some(arg) => {
                        let n = self.evaluate_view(arg)?.to_number();
                        if n.is_nan() || n <= 0.0 {
                            0usize
                        } else {
                            (n.trunc() as usize).min(10_000)
                        }
                    }
                    None => 0usize,
                };
                Ok(EvaluatedValue::String(s.repeat(count)))
            }
            "charAt" => {
                let (target, first) = if let Some(target) = target_val {
                    (target, 0)
                } else {
                    (
                        self.evaluate_view(
                            args.get(0).ok_or("Missing target argument for charAt")?,
                        )?,
                        1,
                    )
                };
                if matches!(target, EvaluatedValue::Null) {
                    return Ok(EvaluatedValue::Null);
                }
                let s = target.coerce_to_string();
                let idx = match args.get(first) {
                    Some(arg) => {
                        let n = self.evaluate_view(arg)?.to_number();
                        if n.is_nan() {
                            0.0
                        } else {
                            n.trunc()
                        }
                    }
                    None => 0.0,
                };
                if idx < 0.0 {
                    return Ok(EvaluatedValue::String(String::new()));
                }
                let ch = s
                    .encode_utf16()
                    .nth(idx as usize)
                    .map(|u| String::from_utf16_lossy(&[u]))
                    .unwrap_or_default();
                Ok(EvaluatedValue::String(ch))
            }
            "at" => {
                let (target, first) = if let Some(target) = target_val {
                    (target, 0)
                } else {
                    (self.evaluate_view(args.get(0).ok_or("Missing target argument for at")?)?, 1)
                };
                let idx = match args.get(first) {
                    Some(arg) => {
                        let n = self.evaluate_view(arg)?.to_number();
                        if n.is_nan() {
                            0i64
                        } else {
                            n.trunc() as i64
                        }
                    }
                    None => 0i64,
                };
                match target {
                    EvaluatedValue::Array(items) => {
                        let len = items.len() as i64;
                        let resolved = if idx < 0 { len + idx } else { idx };
                        if resolved >= 0 && (resolved as usize) < items.len() {
                            Ok(items[resolved as usize].clone())
                        } else {
                            Ok(EvaluatedValue::Null)
                        }
                    }
                    EvaluatedValue::String(s) => {
                        let units: Vec<u16> = s.encode_utf16().collect();
                        let len = units.len() as i64;
                        let resolved = if idx < 0 { len + idx } else { idx };
                        if resolved >= 0 && (resolved as usize) < units.len() {
                            Ok(EvaluatedValue::String(String::from_utf16_lossy(&[
                                units[resolved as usize]
                            ])))
                        } else {
                            Ok(EvaluatedValue::Null)
                        }
                    }
                    EvaluatedValue::Null => Ok(EvaluatedValue::Null),
                    _ => Ok(EvaluatedValue::Null),
                }
            }
            "indexOf" => {
                let (target, first) = if let Some(target) = target_val {
                    (target, 0)
                } else {
                    (
                        self.evaluate_view(
                            args.get(0).ok_or("Missing target argument for indexOf")?,
                        )?,
                        1,
                    )
                };
                let needle = self
                    .evaluate_view(args.get(first).ok_or("Missing search argument for indexOf")?)?;
                let from_opt = match args.get(first + 1) {
                    Some(arg) => {
                        let n = self.evaluate_view(arg)?.to_number();
                        Some(if n.is_nan() { 0i64 } else { n.trunc() as i64 })
                    }
                    None => None,
                };
                match target {
                    EvaluatedValue::Array(items) => {
                        let len = items.len() as i64;
                        if len == 0 {
                            return Ok(EvaluatedValue::Number(-1.0));
                        }
                        let n = from_opt.unwrap_or(0);
                        if n >= len {
                            return Ok(EvaluatedValue::Number(-1.0));
                        }
                        let start = if n >= 0 { n as usize } else { (len + n).max(0) as usize };
                        let found = items[start..]
                            .iter()
                            .position(|item| self.compare_equal(item, &needle))
                            .map(|pos| (start + pos) as f64)
                            .unwrap_or(-1.0);
                        Ok(EvaluatedValue::Number(found))
                    }
                    EvaluatedValue::String(s) => {
                        let hay_units: Vec<u16> = s.encode_utf16().collect();
                        let needle_units: Vec<u16> =
                            needle.coerce_to_string().encode_utf16().collect();
                        let len = hay_units.len() as i64;
                        let start = from_opt.unwrap_or(0).clamp(0, len) as usize;
                        if needle_units.is_empty() {
                            return Ok(EvaluatedValue::Number(start as f64));
                        }
                        if needle_units.len() > hay_units.len()
                            || start + needle_units.len() > hay_units.len()
                        {
                            return Ok(EvaluatedValue::Number(-1.0));
                        }
                        let found = (start..=(hay_units.len() - needle_units.len()))
                            .find(|&i| hay_units[i..i + needle_units.len()] == needle_units[..])
                            .map(|i| i as f64)
                            .unwrap_or(-1.0);
                        Ok(EvaluatedValue::Number(found))
                    }
                    EvaluatedValue::Null => Ok(EvaluatedValue::Null),
                    _ => Ok(EvaluatedValue::Number(-1.0)),
                }
            }
            "lastIndexOf" => {
                let (target, first) = if let Some(target) = target_val {
                    (target, 0)
                } else {
                    (
                        self.evaluate_view(
                            args.get(0).ok_or("Missing target argument for lastIndexOf")?,
                        )?,
                        1,
                    )
                };
                let needle = self.evaluate_view(
                    args.get(first).ok_or("Missing search argument for lastIndexOf")?,
                )?;
                let from_opt = match args.get(first + 1) {
                    Some(arg) => {
                        let n = self.evaluate_view(arg)?.to_number();
                        Some(if n.is_nan() { 0i64 } else { n.trunc() as i64 })
                    }
                    None => None,
                };
                match target {
                    EvaluatedValue::Array(items) => {
                        let len = items.len() as i64;
                        if len == 0 {
                            return Ok(EvaluatedValue::Number(-1.0));
                        }
                        let n = from_opt.unwrap_or(len - 1);
                        let end = if n >= 0 { n.min(len - 1) } else { len + n };
                        if end < 0 {
                            return Ok(EvaluatedValue::Number(-1.0));
                        }
                        let end_usize = end as usize;
                        let found = (0..=end_usize)
                            .rev()
                            .find(|&i| self.compare_equal(&items[i], &needle))
                            .map(|pos| pos as f64)
                            .unwrap_or(-1.0);
                        Ok(EvaluatedValue::Number(found))
                    }
                    EvaluatedValue::String(s) => {
                        let hay_units: Vec<u16> = s.encode_utf16().collect();
                        let needle_units: Vec<u16> =
                            needle.coerce_to_string().encode_utf16().collect();
                        let len = hay_units.len() as i64;
                        if needle_units.len() > hay_units.len() {
                            return Ok(EvaluatedValue::Number(-1.0));
                        }
                        let max_start = (hay_units.len() - needle_units.len()) as i64;
                        let start_limit =
                            from_opt.unwrap_or(max_start).clamp(0, max_start) as usize;
                        if needle_units.is_empty() {
                            return Ok(EvaluatedValue::Number(start_limit as f64));
                        }
                        let found = (0..=start_limit)
                            .rev()
                            .find(|&i| hay_units[i..i + needle_units.len()] == needle_units[..])
                            .map(|i| i as f64)
                            .unwrap_or(-1.0);
                        Ok(EvaluatedValue::Number(found))
                    }
                    EvaluatedValue::Null => Ok(EvaluatedValue::Null),
                    _ => Ok(EvaluatedValue::Number(-1.0)),
                }
            }
            "concat" => {
                let (target, first) = if let Some(target) = target_val {
                    (target, 0)
                } else {
                    (
                        self.evaluate_view(
                            args.get(0).ok_or("Missing target argument for concat")?,
                        )?,
                        1,
                    )
                };
                match target {
                    EvaluatedValue::Array(mut out) => {
                        for arg in args.iter().skip(first) {
                            match self.evaluate_view(arg)? {
                                EvaluatedValue::Array(items) => out.extend(items),
                                other => out.push(other),
                            }
                        }
                        Ok(EvaluatedValue::Array(out))
                    }
                    EvaluatedValue::String(mut out) => {
                        for arg in args.iter().skip(first) {
                            out.push_str(&self.evaluate_view(arg)?.coerce_to_string());
                        }
                        Ok(EvaluatedValue::String(out))
                    }
                    EvaluatedValue::Null => Ok(EvaluatedValue::Null),
                    other => {
                        let mut out = other.coerce_to_string();
                        for arg in args.iter().skip(first) {
                            out.push_str(&self.evaluate_view(arg)?.coerce_to_string());
                        }
                        Ok(EvaluatedValue::String(out))
                    }
                }
            }

            _ => Err(format!("Unsupported function call or operator: {}", function)),
        }
    }

    pub(crate) fn add_values(
        &self,
        left: EvaluatedValue,
        right: EvaluatedValue,
    ) -> Result<EvaluatedValue, String> {
        // Two lists concatenate: the comprehension encoding builds its
        // result with `accu + [item]`.
        if let (EvaluatedValue::Array(mut l_arr), EvaluatedValue::Array(r_arr)) =
            (left.clone(), right.clone())
        {
            l_arr.extend(r_arr);
            return Ok(EvaluatedValue::Array(l_arr));
        }
        // JavaScript's `+`: text on either side (an object or a list is
        // text here) concatenates the ToString of both; otherwise the
        // ToNumber of both add.
        let is_text = |v: &EvaluatedValue| {
            matches!(
                v,
                EvaluatedValue::String(_) | EvaluatedValue::Array(_) | EvaluatedValue::Object(_)
            )
        };
        if is_text(&left) || is_text(&right) {
            return Ok(EvaluatedValue::String(format!(
                "{}{}",
                left.coerce_to_string(),
                right.coerce_to_string()
            )));
        }
        Ok(EvaluatedValue::Number(left.to_number() + right.to_number()))
    }

    pub(crate) fn sub_values(
        &self,
        left: EvaluatedValue,
        right: EvaluatedValue,
    ) -> Result<EvaluatedValue, String> {
        Ok(EvaluatedValue::Number(left.to_number() - right.to_number()))
    }

    pub(crate) fn mul_values(
        &self,
        left: EvaluatedValue,
        right: EvaluatedValue,
    ) -> Result<EvaluatedValue, String> {
        Ok(EvaluatedValue::Number(left.to_number() * right.to_number()))
    }

    pub(crate) fn div_values(
        &self,
        left: EvaluatedValue,
        right: EvaluatedValue,
    ) -> Result<EvaluatedValue, String> {
        // IEEE division, as JavaScript's: `1 / 0` is `Infinity`, `0 / 0`
        // is `NaN`; neither is an error.
        Ok(EvaluatedValue::Number(left.to_number() / right.to_number()))
    }

    pub(crate) fn compare_equal(&self, left: &EvaluatedValue, right: &EvaluatedValue) -> bool {
        left == right
    }

    /// Strongly-typed comparison when either operand is `sys.platform` (`Platform.OS`):
    /// compares the [`aether_style_kv::Platform`] enum code stored on `StateStore`
    /// directly against a `Platform` enum integer literal (`int64_value`).
    pub(crate) fn eval_platform_comparison(
        &mut self,
        a0: ProtoExprView<'_>,
        a1: ProtoExprView<'_>,
    ) -> Option<bool> {
        let is_plat_ident = |expr: ProtoExprView<'_>| -> bool {
            matches!(
                expr.expr_kind(),
                ExprKindOneof::IdentExpr(id)
                    if matches!(
                        id.name().to_str(),
                        Ok(
                            "sys.platform"
                            | "Platform.OS"
                            | "Aether.Platform.OS"
                            | "Aether.sys.platform"
                            | "state.sys.platform"
                        )
                    )
            )
        };
        let other_expr = if is_plat_ident(a0) {
            a1
        } else if is_plat_ident(a1) {
            a0
        } else {
            return None;
        };
        let plat = if let Some(local_val) = self.lookup_local("sys.platform") {
            match local_val {
                EvaluatedValue::Number(n) if n.fract() == 0.0 => {
                    aether_style_kv::Platform::try_from(*n as i32)
                        .unwrap_or(aether_style_kv::Platform::Unspecified)
                }
                EvaluatedValue::String(s) => aether_style_kv::parse_platform_enum(s)
                    .unwrap_or(aether_style_kv::Platform::Unspecified),
                _ => aether_style_kv::Platform::Unspecified,
            }
        } else {
            self.record_read_key("sys.platform");
            self.state_store.get_platform()
        };
        let other = self.evaluate_view(other_expr).ok()?;
        match other {
            EvaluatedValue::Number(n) if n.fract() == 0.0 => Some((n as i32) == i32::from(plat)),
            EvaluatedValue::String(s) => {
                if let Some(target_plat) = aether_style_kv::parse_platform_enum(&s) {
                    Some(plat == target_plat && plat != aether_style_kv::Platform::Unspecified)
                } else {
                    let stored = self.state_store.get_state("sys.platform".to_string());
                    Some(stored.as_deref() == Some(s.as_str()))
                }
            }
            _ => Some(false),
        }
    }

    /// JavaScript's `<`: two strings compare as text, anything else as
    /// numbers, and `NaN` compares false.
    pub(crate) fn compare_less(
        &self,
        left: &EvaluatedValue,
        right: &EvaluatedValue,
    ) -> Result<bool, String> {
        if let (EvaluatedValue::String(l_str), EvaluatedValue::String(r_str)) = (left, right) {
            return Ok(l_str < r_str);
        }
        Ok(left.to_number() < right.to_number())
    }

    /// JavaScript's `<=`: not simply `<` or `==`, since `"1" <= 1` compares
    /// as numbers and `NaN <= NaN` is false.
    pub(crate) fn compare_less_equal(&self, left: &EvaluatedValue, right: &EvaluatedValue) -> bool {
        if let (EvaluatedValue::String(l_str), EvaluatedValue::String(r_str)) = (left, right) {
            return l_str <= r_str;
        }
        let (l, r) = (left.to_number(), right.to_number());
        !(l.is_nan() || r.is_nan()) && l <= r
    }
}

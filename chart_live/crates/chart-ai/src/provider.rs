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

//! Bring-your-own-model chat: request bodies and response parsing for OpenAI-compatible
//! (OpenAI, Gemini's OpenAI endpoint, Ollama, vLLM), Anthropic Messages and Gemini
//! `generateContent` APIs, with text and image parts.
//!
//! Building and parsing are pure, so hosts with their own HTTP stack (OkHttp, URLSession,
//! `fetch`) use them directly (see [`crate::ffi_call`]). [`CurlTransport`] sends requests for
//! command lines: `http://` over a plain socket, `https://` through `curl`.

use serde_json::{json, Value};

/// Which wire format to speak.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiKind {
    /// `POST {endpoint}` with `{model, messages}` (Chat Completions).
    OpenAi,
    /// `POST {endpoint}` with `{model, system, messages, max_tokens}`.
    Anthropic,
    /// `POST {endpoint}` (`.../models/{model}:generateContent`) with `{contents}`.
    Gemini,
}

impl ApiKind {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.to_ascii_lowercase().as_str() {
            "openai" | "openai-compatible" | "ollama" | "vllm" => Self::OpenAi,
            "anthropic" | "claude" => Self::Anthropic,
            "gemini" | "google" => Self::Gemini,
            _ => return None,
        })
    }
}

/// A model endpoint.
#[derive(Debug, Clone)]
pub struct Provider {
    pub kind: ApiKind,
    pub endpoint: String,
    pub model: String,
    pub api_key: Option<String>,
    /// Sampling temperature (omitted when `None`).
    pub temperature: Option<f64>,
    pub max_tokens: u32,
}

impl Provider {
    /// A provider from a short name and model, with the public default endpoint and the API key
    /// from the conventional environment variable (`GEMINI_API_KEY`, `OPENAI_API_KEY`,
    /// `ANTHROPIC_API_KEY`). `CHART_LIVE_AI_ENDPOINT` / `CHART_LIVE_AI_KEY` override both.
    pub fn from_env(name: &str, model: &str) -> Result<Self, String> {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        let (kind, endpoint, key_var) = match name.to_ascii_lowercase().as_str() {
            "gemini" | "google" => (
                ApiKind::OpenAi,
                "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions".to_string(),
                "GEMINI_API_KEY",
            ),
            "gemini-native" => (
                ApiKind::Gemini,
                format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"),
                "GEMINI_API_KEY",
            ),
            "openai" => (ApiKind::OpenAi, "https://api.openai.com/v1/chat/completions".to_string(), "OPENAI_API_KEY"),
            "anthropic" | "claude" => (ApiKind::Anthropic, "https://api.anthropic.com/v1/messages".to_string(), "ANTHROPIC_API_KEY"),
            "ollama" => (ApiKind::OpenAi, "http://127.0.0.1:11434/v1/chat/completions".to_string(), "OLLAMA_API_KEY"),
            other => return Err(format!("unknown provider `{other}` (gemini, openai, anthropic, ollama)")),
        };
        Ok(Self {
            kind,
            endpoint: env("CHART_LIVE_AI_ENDPOINT").unwrap_or(endpoint),
            model: model.to_string(),
            api_key: env("CHART_LIVE_AI_KEY").or_else(|| env(key_var)),
            temperature: Some(0.2),
            max_tokens: 8192,
        })
    }
}

/// A piece of a chat message.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Text(String),
    /// An image as `(mime, base64)`.
    Image(String, String),
}

/// One chat turn.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// `system`, `user` or `assistant`.
    pub role: String,
    pub parts: Vec<Part>,
}

impl Message {
    pub fn text(role: &str, text: impl Into<String>) -> Self {
        Self { role: role.into(), parts: vec![Part::Text(text.into())] }
    }

    /// Concatenated text parts.
    pub fn text_content(&self) -> String {
        self.parts
            .iter()
            .filter_map(|p| if let Part::Text(t) = p { Some(t.as_str()) } else { None })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn to_json(&self) -> Value {
        json!({
            "role": self.role,
            "parts": self.parts.iter().map(|p| match p {
                Part::Text(t) => json!({"text": t}),
                Part::Image(m, d) => json!({"image": {"mime": m, "base64": d}}),
            }).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(v: &Value) -> Option<Self> {
        let role = v.get("role")?.as_str()?.to_string();
        if let Some(s) = v.get("content").and_then(Value::as_str) {
            return Some(Self::text(&role, s));
        }
        let parts = v
            .get("parts")?
            .as_array()?
            .iter()
            .filter_map(|p| {
                if let Some(t) = p.get("text").and_then(Value::as_str) {
                    Some(Part::Text(t.to_string()))
                } else {
                    let img = p.get("image")?;
                    Some(Part::Image(img.get("mime")?.as_str()?.into(), img.get("base64")?.as_str()?.into()))
                }
            })
            .collect();
        Some(Self { role, parts })
    }
}

/// An HTTP request to send.
#[derive(Debug, Clone, PartialEq)]
pub struct HttpRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl HttpRequest {
    pub fn to_json(&self) -> Value {
        json!({
            "url": self.url,
            "method": "POST",
            "headers": self.headers.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
            "body": self.body,
        })
    }
}

/// The request for `messages` on `provider`.
pub fn build_request(provider: &Provider, messages: &[Message]) -> HttpRequest {
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    let key = provider.api_key.as_deref().map(str::trim).filter(|k| !k.is_empty() && !k.contains(['\r', '\n']));
    let body = match provider.kind {
        ApiKind::OpenAi => {
            if let Some(k) = key {
                headers.push(("Authorization".into(), format!("Bearer {k}")));
            }
            let msgs: Vec<Value> = messages
                .iter()
                .map(|m| {
                    if m.parts.iter().all(|p| matches!(p, Part::Text(_))) {
                        json!({"role": m.role, "content": m.text_content()})
                    } else {
                        json!({"role": m.role, "content": m.parts.iter().map(|p| match p {
                            Part::Text(t) => json!({"type": "text", "text": t}),
                            Part::Image(mime, b64) => json!({"type": "image_url", "image_url": {"url": format!("data:{mime};base64,{b64}")}}),
                        }).collect::<Vec<_>>()})
                    }
                })
                .collect();
            let mut b = json!({"model": provider.model, "messages": msgs, "max_tokens": provider.max_tokens});
            if let Some(t) = provider.temperature {
                b["temperature"] = json!(t);
            }
            b
        }
        ApiKind::Anthropic => {
            if let Some(k) = key {
                headers.push(("x-api-key".into(), k.to_string()));
            }
            headers.push(("anthropic-version".into(), "2023-06-01".into()));
            let system: Vec<String> = messages.iter().filter(|m| m.role == "system").map(Message::text_content).collect();
            let msgs: Vec<Value> = messages
                .iter()
                .filter(|m| m.role != "system")
                .map(|m| {
                    json!({"role": m.role, "content": m.parts.iter().map(|p| match p {
                        Part::Text(t) => json!({"type": "text", "text": t}),
                        Part::Image(mime, b64) => json!({"type": "image", "source": {"type": "base64", "media_type": mime, "data": b64}}),
                    }).collect::<Vec<_>>()})
                })
                .collect();
            let mut b = json!({"model": provider.model, "max_tokens": provider.max_tokens, "messages": msgs});
            if !system.is_empty() {
                b["system"] = json!(system.join("\n\n"));
            }
            if let Some(t) = provider.temperature {
                b["temperature"] = json!(t);
            }
            b
        }
        ApiKind::Gemini => {
            if let Some(k) = key {
                headers.push(("x-goog-api-key".into(), k.to_string()));
            }
            let system: Vec<String> = messages.iter().filter(|m| m.role == "system").map(Message::text_content).collect();
            let contents: Vec<Value> = messages
                .iter()
                .filter(|m| m.role != "system")
                .map(|m| {
                    json!({"role": if m.role == "assistant" { "model" } else { "user" }, "parts": m.parts.iter().map(|p| match p {
                        Part::Text(t) => json!({"text": t}),
                        Part::Image(mime, b64) => json!({"inline_data": {"mime_type": mime, "data": b64}}),
                    }).collect::<Vec<_>>()})
                })
                .collect();
            let mut b = json!({"contents": contents, "generationConfig": {"maxOutputTokens": provider.max_tokens}});
            if !system.is_empty() {
                b["systemInstruction"] = json!({"parts": [{"text": system.join("\n\n")}]});
            }
            if let Some(t) = provider.temperature {
                b["generationConfig"]["temperature"] = json!(t);
            }
            b
        }
    };
    HttpRequest { url: provider.endpoint.clone(), headers, body: body.to_string() }
}

/// The assistant text in a response body for `kind`.
pub fn parse_response(kind: ApiKind, body: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| {
        let preview: String = body.chars().take(200).collect();
        format!("model response is not JSON ({e}): {preview}")
    })?;
    if let Some(err) = v.get("error") {
        let msg = err.get("message").and_then(Value::as_str).map_or_else(|| err.to_string(), str::to_string);
        return Err(format!("model error: {msg}"));
    }
    let text = match kind {
        ApiKind::OpenAi => {
            let c = &v["choices"][0]["message"]["content"];
            match c {
                Value::String(s) => Some(s.clone()),
                Value::Array(parts) => Some(parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("")),
                _ => None,
            }
        }
        ApiKind::Anthropic => v["content"]
            .as_array()
            .map(|a| a.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("")),
        // Skip thought summaries (`"thought": true`).
        ApiKind::Gemini => v["candidates"][0]["content"]["parts"].as_array().map(|a| {
            a.iter().filter(|p| p["thought"] != Value::Bool(true)).filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("")
        }),
    };
    text.filter(|t| !t.trim().is_empty()).ok_or_else(|| {
        let reason = [&v["choices"][0]["finish_reason"], &v["stop_reason"], &v["candidates"][0]["finishReason"]]
            .into_iter()
            .find_map(|r| r.as_str());
        match reason {
            Some(r) => format!("model returned no text (finish reason: {r})"),
            None => "model returned no text".to_string(),
        }
    })
}

/// Sends an [`HttpRequest`] and returns the response body.
pub trait Transport {
    fn post(&self, req: &HttpRequest) -> Result<String, String>;
}

/// Runs one chat completion through `transport`.
pub fn complete(provider: &Provider, messages: &[Message], transport: &dyn Transport) -> Result<String, String> {
    let req = build_request(provider, messages);
    parse_response(provider.kind, &transport.post(&req)?)
}

/// `http://` over a plain socket, `https://` through the `curl` command.
pub struct CurlTransport {
    pub timeout_secs: u64,
}

impl Default for CurlTransport {
    fn default() -> Self {
        Self { timeout_secs: 180 }
    }
}

impl Transport for CurlTransport {
    fn post(&self, req: &HttpRequest) -> Result<String, String> {
        let url = req.url.trim();
        if url.is_empty() || url.bytes().any(|b| b <= 0x20 || b == 0x7f) {
            return Err("AI endpoint URL is empty or has invalid characters".into());
        }
        if let Some(rest) = url.strip_prefix("http://") {
            return post_plain(rest, req, self.timeout_secs);
        }
        if url.starts_with("https://") {
            return post_curl(url, req, self.timeout_secs);
        }
        Err("AI endpoint must start with http:// or https://".into())
    }
}

fn safe_header(k: &str, v: &str) -> bool {
    !k.is_empty() && !k.contains([':', '\r', '\n']) && !v.contains(['\r', '\n'])
}

fn post_curl(url: &str, req: &HttpRequest, timeout: u64) -> Result<String, String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut cmd = Command::new("curl");
    cmd.args(["-sS", "--max-time", &timeout.to_string(), "-X", "POST", "-w", "\n%{http_code}"]);
    // Headers carrying a key go through a temporary file (`-H @file`), so the key never shows
    // in the process list.
    let mut header_file = None;
    let secret = req.headers.iter().any(|(k, _)| {
        let k = k.to_ascii_lowercase();
        k == "authorization" || k.contains("key")
    });
    if secret {
        let path = std::env::temp_dir().join(format!("chart-live-ai-{}-{}.hdr", std::process::id(), rand_suffix()));
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let mut f = opts.open(&path).map_err(|e| format!("cannot write header file: {e}"))?;
        for (k, v) in &req.headers {
            if safe_header(k, v) {
                writeln!(f, "{k}: {v}").map_err(|e| e.to_string())?;
            }
        }
        cmd.arg("-H").arg(format!("@{}", path.display()));
        header_file = Some(path);
    } else {
        for (k, v) in &req.headers {
            if safe_header(k, v) {
                cmd.arg("-H").arg(format!("{k}: {v}"));
            }
        }
    }
    cmd.args(["--data-binary", "@-", "--", url]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let result = (|| {
        let mut child = cmd.spawn().map_err(|e| format!("cannot run curl: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(req.body.as_bytes()).map_err(|e| format!("cannot send request: {e}"))?;
        }
        let out = child.wait_with_output().map_err(|e| format!("curl failed: {e}"))?;
        if !out.status.success() {
            return Err(format!("HTTPS request failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let (body, code) = text.rsplit_once('\n').unwrap_or((&text, "200"));
        let code: u16 = code.trim().parse().unwrap_or(0);
        if !(200..300).contains(&code) {
            let preview: String = body.chars().take(300).collect();
            return Err(format!("AI endpoint HTTP {code}: {preview}"));
        }
        Ok(body.to_string())
    })();
    if let Some(p) = header_file {
        let _ = std::fs::remove_file(p);
    }
    result
}

fn rand_suffix() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0)
}

fn post_plain(rest: &str, req: &HttpRequest, timeout: u64) -> Result<String, String> {
    use std::io::{Read, Write};
    use std::net::{TcpStream, ToSocketAddrs};
    use std::time::Duration;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return Err("AI endpoint URL has no host".into());
    }
    let host_port = if authority.contains(':') { authority.to_string() } else { format!("{authority}:80") };
    let addr = host_port
        .to_socket_addrs()
        .map_err(|e| format!("cannot resolve {host_port}: {e}"))?
        .next()
        .ok_or_else(|| format!("no address for {host_port}"))?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(15)).map_err(|e| format!("cannot connect to {host_port}: {e}"))?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(timeout)));
    let mut head = format!("POST {path} HTTP/1.1\r\nHost: {authority}\r\nContent-Length: {}\r\nConnection: close\r\n", req.body.len());
    for (k, v) in &req.headers {
        if safe_header(k, v) {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
    }
    head.push_str("\r\n");
    s.write_all(head.as_bytes()).and_then(|()| s.write_all(req.body.as_bytes())).map_err(|e| format!("cannot send request: {e}"))?;
    let mut resp = Vec::new();
    if let Err(e) = s.take(32 * 1024 * 1024).read_to_end(&mut resp) {
        if resp.is_empty() {
            if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) {
                return Err(format!("no response within {timeout}s (timed out)"));
            }
            return Err(format!("cannot read response: {e}"));
        }
    }
    let end = resp.windows(4).position(|w| w == b"\r\n\r\n").ok_or("malformed HTTP response")?;
    let headers = String::from_utf8_lossy(&resp[..end]).to_string();
    let code: u16 = headers.lines().next().and_then(|l| l.split_whitespace().nth(1)).and_then(|c| c.parse().ok()).unwrap_or(500);
    let raw = &resp[end + 4..];
    let body = if headers.to_ascii_lowercase().contains("transfer-encoding: chunked") { dechunk(raw) } else { raw.to_vec() };
    let body = String::from_utf8_lossy(&body).to_string();
    if !(200..300).contains(&code) {
        return Err(format!("AI endpoint HTTP {code}: {}", body.chars().take(300).collect::<String>()));
    }
    Ok(body)
}

fn dechunk(mut raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let Some(nl) = raw.windows(2).position(|w| w == b"\r\n") else { break };
        let size = usize::from_str_radix(String::from_utf8_lossy(&raw[..nl]).split(';').next().unwrap_or("0").trim(), 16).unwrap_or(0);
        raw = &raw[nl + 2..];
        if size == 0 || raw.len() < size {
            break;
        }
        out.extend_from_slice(&raw[..size]);
        raw = raw.get(size + 2..).unwrap_or(&[]);
    }
    out
}

/// Replies with scripted responses in order (tests, offline evals). Each reply is the assistant
/// text; the transport wraps it in an OpenAI-shaped body.
pub struct MockTransport {
    replies: std::sync::Mutex<std::collections::VecDeque<String>>,
    /// Every request body seen, for assertions.
    pub seen: std::sync::Mutex<Vec<String>>,
}

impl MockTransport {
    pub fn new(replies: impl IntoIterator<Item = String>) -> Self {
        Self { replies: std::sync::Mutex::new(replies.into_iter().collect()), seen: std::sync::Mutex::new(Vec::new()) }
    }
}

impl Transport for MockTransport {
    fn post(&self, req: &HttpRequest) -> Result<String, String> {
        self.seen.lock().map_err(|e| e.to_string())?.push(req.body.clone());
        let next = self.replies.lock().map_err(|e| e.to_string())?.pop_front().ok_or("mock transport ran out of replies")?;
        Ok(json!({"choices": [{"message": {"role": "assistant", "content": next}}]}).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider(kind: ApiKind) -> Provider {
        Provider { kind, endpoint: "https://x.test/v1".into(), model: "m".into(), api_key: Some("k".into()), temperature: None, max_tokens: 100 }
    }

    fn msgs() -> Vec<Message> {
        vec![
            Message::text("system", "be brief"),
            Message { role: "user".into(), parts: vec![Part::Text("hi".into()), Part::Image("image/png".into(), "AAAA".into())] },
        ]
    }

    #[test]
    fn builds_each_wire_format() {
        let o = build_request(&provider(ApiKind::OpenAi), &msgs());
        let b: Value = serde_json::from_str(&o.body).unwrap();
        assert_eq!(b["messages"][0]["content"], "be brief");
        assert_eq!(b["messages"][1]["content"][1]["image_url"]["url"], "data:image/png;base64,AAAA");
        assert!(o.headers.contains(&("Authorization".into(), "Bearer k".into())));

        let a = build_request(&provider(ApiKind::Anthropic), &msgs());
        let b: Value = serde_json::from_str(&a.body).unwrap();
        assert_eq!(b["system"], "be brief");
        assert_eq!(b["messages"][0]["content"][1]["source"]["media_type"], "image/png");

        let g = build_request(&provider(ApiKind::Gemini), &msgs());
        let b: Value = serde_json::from_str(&g.body).unwrap();
        assert_eq!(b["systemInstruction"]["parts"][0]["text"], "be brief");
        assert_eq!(b["contents"][0]["parts"][1]["inline_data"]["data"], "AAAA");
        assert!(g.headers.iter().any(|(k, _)| k == "x-goog-api-key"));
    }

    #[test]
    fn parses_each_wire_format_and_errors() {
        assert_eq!(parse_response(ApiKind::OpenAi, r#"{"choices":[{"message":{"content":"ok"}}]}"#).unwrap(), "ok");
        assert_eq!(parse_response(ApiKind::Anthropic, r#"{"content":[{"type":"text","text":"ok"}]}"#).unwrap(), "ok");
        assert_eq!(parse_response(ApiKind::Gemini, r#"{"candidates":[{"content":{"parts":[{"text":"o"},{"text":"k"}]}}]}"#).unwrap(), "ok");
        assert!(parse_response(ApiKind::OpenAi, r#"{"error":{"message":"quota"}}"#).unwrap_err().contains("quota"));
        assert!(parse_response(ApiKind::OpenAi, "<html>").is_err());
        let thought = r#"{"candidates":[{"content":{"parts":[{"text":"plan","thought":true},{"text":"ok"}]}}]}"#;
        assert_eq!(parse_response(ApiKind::Gemini, thought).unwrap(), "ok");
        let cut = r#"{"candidates":[{"content":{"parts":[]},"finishReason":"MAX_TOKENS"}]}"#;
        assert!(parse_response(ApiKind::Gemini, cut).unwrap_err().contains("MAX_TOKENS"));
    }

    #[test]
    fn mock_transport_replays_in_order() {
        let t = MockTransport::new(["a".to_string(), "b".to_string()]);
        let p = provider(ApiKind::OpenAi);
        assert_eq!(complete(&p, &msgs(), &t).unwrap(), "a");
        assert_eq!(complete(&p, &msgs(), &t).unwrap(), "b");
        assert!(complete(&p, &msgs(), &t).is_err());
        assert_eq!(t.seen.lock().unwrap().len(), 3);
    }

    #[test]
    fn dechunks_bodies() {
        assert_eq!(dechunk(b"3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n"), b"abcde");
    }
}

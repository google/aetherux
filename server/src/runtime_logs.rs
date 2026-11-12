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

// In-Memory Ring Buffer & Telemetry Hub for Aether Runtime Logs

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::RwLock;
use tokio::sync::broadcast;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum LogLevel {
    DEBUG = 0,
    INFO = 1,
    WARN = 2,
    ERROR = 3,
    FATAL = 4,
}

impl LogLevel {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_uppercase().as_str() {
            "DEBUG" => LogLevel::DEBUG,
            "INFO" => LogLevel::INFO,
            "WARN" | "WARNING" => LogLevel::WARN,
            "ERROR" => LogLevel::ERROR,
            "FATAL" => LogLevel::FATAL,
            _ => LogLevel::INFO,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            LogLevel::DEBUG => "DEBUG",
            LogLevel::INFO => "INFO",
            LogLevel::WARN => "WARN",
            LogLevel::ERROR => "ERROR",
            LogLevel::FATAL => "FATAL",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SourceLocation {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub id: String,
    pub timestamp: u64,
    pub reload_epoch: u64,
    pub level: LogLevel,
    pub tag: String,
    pub source: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<SourceLocation>,
    #[serde(default = "default_occurrences")]
    pub occurrences: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
}

fn default_occurrences() -> u32 {
    1
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct IngestLogPayload {
    #[serde(default)]
    pub level: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub stack: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default, alias = "line")]
    pub lineno: Option<u32>,
    #[serde(default, alias = "col", alias = "column")]
    pub colno: Option<u32>,
    #[serde(default)]
    pub location: Option<SourceLocation>,
    #[serde(default)]
    pub occurrences: Option<u32>,
    #[serde(default)]
    pub metadata: Option<serde_json::Value>,
    #[serde(default)]
    pub logs: Option<Vec<IngestLogPayload>>,
}

pub struct LogBuffer {
    max_entries: usize,
    entries: RwLock<VecDeque<LogEntry>>,
    next_id: AtomicU64,
    broadcast_tx: broadcast::Sender<LogEntry>,
    log_file_path: Option<PathBuf>,
}

impl LogBuffer {
    pub fn new(max_entries: usize, log_file_path: Option<PathBuf>) -> Self {
        let (tx, _) = broadcast::channel(512);
        Self {
            max_entries: if max_entries == 0 { 2000 } else { max_entries },
            entries: RwLock::new(VecDeque::with_capacity(max_entries.min(2000))),
            next_id: AtomicU64::new(1),
            broadcast_tx: tx,
            log_file_path,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<LogEntry> {
        self.broadcast_tx.subscribe()
    }

    pub fn add_entry(&self, mut entry: LogEntry) {
        if entry.id.is_empty() {
            let id = self.next_id.fetch_add(1, Ordering::Relaxed);
            entry.id = format!("log-{}", id);
        }

        // 1. Broadcast to streaming listeners
        let _ = self.broadcast_tx.send(entry.clone());

        // 2. Append to rotating scratch log file if configured
        if let Some(ref path) = self.log_file_path {
            if let Ok(json_line) = serde_json::to_string(&entry) {
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                use std::io::Write;
                if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                    let _ = writeln!(file, "{}", json_line);
                }
            }
        }

        // 3. Store in bounded ring buffer
        if let Ok(mut guard) = self.entries.write() {
            if guard.len() >= self.max_entries {
                guard.pop_front();
            }
            guard.push_back(entry);
        }
    }

    pub fn ingest(&self, payload: IngestLogPayload, current_epoch: u64) -> Vec<LogEntry> {
        let mut added = Vec::new();
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);

        // Check if this payload is a batch container
        if let Some(batch) = payload.logs {
            for item in batch {
                let entry = self.normalize_payload(item, now_ms, current_epoch);
                self.add_entry(entry.clone());
                added.push(entry);
            }
            return added;
        }

        let entry = self.normalize_payload(payload, now_ms, current_epoch);
        self.add_entry(entry.clone());
        added.push(entry);
        added
    }

    fn normalize_payload(&self, payload: IngestLogPayload, now_ms: u64, current_epoch: u64) -> LogEntry {
        let id_num = self.next_id.fetch_add(1, Ordering::Relaxed);
        let id = format!("log-{}", id_num);
        let level_str = payload.level.as_deref().unwrap_or("ERROR");
        let level = LogLevel::from_str(level_str);
        let tag = payload.tag.unwrap_or_else(|| "WebRuntime".to_string());
        let source = payload.source.unwrap_or_else(|| "web:client".to_string());
        let message = payload.message.unwrap_or_else(|| "Unknown runtime error".to_string());

        let mut loc = payload.location;
        if loc.is_none() && (payload.file.is_some() || payload.lineno.is_some()) {
            loc = Some(SourceLocation {
                file: payload.file,
                line: payload.lineno,
                column: payload.colno,
            });
        }

        LogEntry {
            id,
            timestamp: now_ms,
            reload_epoch: current_epoch,
            level,
            tag,
            source,
            message,
            stack: payload.stack,
            location: loc,
            occurrences: payload.occurrences.unwrap_or(1),
            metadata: payload.metadata,
        }
    }

    pub fn query(
        &self,
        level_filter: Option<LogLevel>,
        tag_filter: Option<&str>,
        source_filter: Option<&str>,
        grep_filter: Option<&str>,
        epoch_filter: Option<u64>,
        limit: usize,
    ) -> Vec<LogEntry> {
        let guard = match self.entries.read() {
            Ok(g) => g,
            Err(_) => return Vec::new(),
        };

        let mut results: Vec<LogEntry> = guard
            .iter()
            .filter(|e| {
                if let Some(ref min_lvl) = level_filter {
                    if e.level < *min_lvl {
                        return false;
                    }
                }
                if let Some(tag) = tag_filter {
                    if !e.tag.eq_ignore_ascii_case(tag) && !e.tag.to_lowercase().contains(&tag.to_lowercase()) {
                        return false;
                    }
                }
                if let Some(src) = source_filter {
                    if !e.source.eq_ignore_ascii_case(src) && !e.source.to_lowercase().contains(&src.to_lowercase()) {
                        return false;
                    }
                }
                if let Some(epoch) = epoch_filter {
                    if e.reload_epoch != epoch {
                        return false;
                    }
                }
                if let Some(pat) = grep_filter {
                    let pat_lower = pat.to_lowercase();
                    let in_msg = e.message.to_lowercase().contains(&pat_lower);
                    let in_tag = e.tag.to_lowercase().contains(&pat_lower);
                    let in_stack = e.stack.as_ref().map(|s| s.to_lowercase().contains(&pat_lower)).unwrap_or(false);
                    if !in_msg && !in_tag && !in_stack {
                        return false;
                    }
                }
                true
            })
            .cloned()
            .collect();

        if limit > 0 && results.len() > limit {
            let start = results.len() - limit;
            results.drain(0..start);
        }

        results
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.entries.write() {
            guard.clear();
        }
    }

    pub fn len(&self) -> usize {
        self.entries.read().map(|g| g.len()).unwrap_or(0)
    }
}

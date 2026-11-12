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

// Asynchronous, non-blocking log dispatcher for AetherUX Server

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

static LOG_TX: OnceLock<UnboundedSender<String>> = OnceLock::new();
static LOGGING_ENABLED: AtomicBool = AtomicBool::new(true);

pub fn init_async_logger() {
    let (tx, mut rx) = unbounded_channel::<String>();
    LOG_TX.set(tx).ok();
    tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            println!("{}", msg);
        }
    });
}

pub fn set_logging_enabled(enabled: bool) {
    LOGGING_ENABLED.store(enabled, Ordering::Relaxed);
}

#[inline(always)]
pub fn is_logging_enabled() -> bool {
    LOGGING_ENABLED.load(Ordering::Relaxed)
}

pub fn log_message(msg: String) {
    if !is_logging_enabled() {
        return;
    }
    if let Some(tx) = LOG_TX.get() {
        let _ = tx.send(msg);
    } else {
        println!("{}", msg);
    }
}

#[macro_export]
macro_rules! aether_log {
    ($($arg:tt)*) => {
        if $crate::logger::is_logging_enabled() {
            $crate::logger::log_message(format!($($arg)*));
        }
    };
}


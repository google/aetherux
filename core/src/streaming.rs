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

// core/src/streaming.rs
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::sync::RwLock;

/// Internal thread-safe receiver that accumulates streaming network chunks
/// into a contiguous growing byte buffer.
pub struct AetherStreamReceiverInternal {
    buffer: RwLock<Vec<u8>>,
    bytes_received: AtomicUsize,
    total_expected_bytes: AtomicUsize,
}

impl AetherStreamReceiverInternal {
    pub fn new(expected_size: usize) -> Self {
        Self {
            buffer: RwLock::new(Vec::with_capacity(expected_size)),
            bytes_received: AtomicUsize::new(0),
            total_expected_bytes: AtomicUsize::new(expected_size),
        }
    }

    /// Appends a newly arrived chunk of bytes to the contiguous buffer.
    pub fn append_chunk(&self, chunk: &[u8]) {
        let mut buf = self.buffer.write().unwrap_or_else(|e| e.into_inner());
        buf.extend_from_slice(chunk);
        self.bytes_received.store(buf.len(), Ordering::SeqCst);
    }

    /// Returns a snapshot copy of the currently received buffer and its length.
    pub fn get_partial_buffer(&self) -> (Vec<u8>, usize) {
        let buf = self.buffer.read().unwrap_or_else(|e| e.into_inner());
        (buf.clone(), self.bytes_received.load(Ordering::SeqCst))
    }

    pub fn bytes_received(&self) -> usize {
        self.bytes_received.load(Ordering::SeqCst)
    }

    pub fn total_expected_bytes(&self) -> usize {
        self.total_expected_bytes.load(Ordering::SeqCst)
    }

    pub fn is_complete(&self) -> bool {
        self.bytes_received() >= self.total_expected_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stream_receiver_accumulation() {
        let receiver = AetherStreamReceiverInternal::new(10);
        assert_eq!(receiver.bytes_received(), 0);
        assert_eq!(receiver.total_expected_bytes(), 10);
        assert!(!receiver.is_complete());

        // Append first chunk
        receiver.append_chunk(&[1, 2, 3]);
        assert_eq!(receiver.bytes_received(), 3);
        let (buf, len) = receiver.get_partial_buffer();
        assert_eq!(len, 3);
        assert_eq!(buf, vec![1, 2, 3]);
        assert!(!receiver.is_complete());

        // Append second chunk
        receiver.append_chunk(&[4, 5, 6, 7, 8, 9, 10]);
        assert_eq!(receiver.bytes_received(), 10);
        let (buf, len) = receiver.get_partial_buffer();
        assert_eq!(len, 10);
        assert_eq!(buf, vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
        assert!(receiver.is_complete());
    }
}

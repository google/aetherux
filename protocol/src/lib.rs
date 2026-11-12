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

pub mod panic_guard;
pub mod status;

#[cfg(test)]
mod tests {
    use super::panic_guard::catch_ffi_boundary;
    use super::status::{AetherStatusCode, take_last_status};

    #[test]
    fn test_panic_guard_traps_panic() {
        let res = catch_ffi_boundary(-1, || {
            panic!("Simulated intentional panic in Rust transcode engine");
        });
        assert_eq!(res, -1);
        let status = take_last_status();
        assert_eq!(status.code, AetherStatusCode::Internal);
    }

    #[test]
    fn test_panic_guard_success() {
        let res = catch_ffi_boundary(-1, || Ok(42));
        assert_eq!(res, 42);
        let status = take_last_status();
        assert_eq!(status.code, AetherStatusCode::Ok);
    }
}

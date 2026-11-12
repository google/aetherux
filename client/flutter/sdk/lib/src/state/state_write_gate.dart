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

/// State write trust gate delegating key namespace validation and `sandbox.*`
/// rewriting to Rust's `StateStore` (`c_aether_gated_state_key`,
/// `c_aether_control_read_key`, `c_aether_state_store_write_gated`).
library;

import '../ffi/core_bridge.dart';
import '../ffi/upb_ffi_utils.dart';

/// Origin of a state mutation matching `StateWriteSource` (`#[repr(i32)]`) in
/// `core/src/lib.rs`.
enum StateWriteSource {
  /// Layout-authored command, user control input, or custom component write.
  layoutCommand(0),

  /// Lifecycle or target key of a `SERVER_ACTION` (`loading_key`, `error_key`,
  /// `target_key`).
  serverAction(1),

  /// Key extracted from a server-action response body (`state_delta` or JSON).
  serverResponse(2);

  const StateWriteSource(this.wireValue);

  /// Integer wire value passed to `StateWriteSource::from_i32`.
  final int wireValue;
}

/// Stateless helper exposing Rust's state-write gate and control read-key
/// mapping.
abstract final class StateWriteGate {
  /// Returns the effective state key that [key] resolves to when written from
  /// [source] under [isTrusted] (`sandbox.<key>` on untrusted routes for
  /// `storage.`/`session.` keys), or `null` when the write is rejected.
  static String? gatedKey({
    required String key,
    required bool isTrusted,
    required StateWriteSource source,
  }) => withUtf8Bytes(
    key,
    (kp, kl) => cBridgeReadOptionalString(
      (ob, bc) => c_aether_gated_state_key(
        kp,
        kl,
        isTrusted ? 1 : 0,
        source.wireValue,
        ob,
        bc,
      ),
      c_aether_read_result_bytes,
    ),
  );

  /// Returns the state key an interactive form control (`INPUT`, `CHECKBOX`,
  /// `SWITCH`, `SLIDER`, `PICKER`) reads under [isTrusted] (`sandbox.<key>` on
  /// untrusted routes when `storage.`/`session.`).
  static String controlReadKey({
    required String key,
    required bool isTrusted,
  }) => withUtf8Bytes(
    key,
    (kp, kl) => cBridgeReadString(
      (ob, bc) => c_aether_control_read_key(kp, kl, isTrusted ? 1 : 0, ob, bc),
      c_aether_read_result_bytes,
    ),
  );
}

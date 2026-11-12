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

/// Canonical failure messages for server actions and resource fetches
/// (STATE_SEMANTICS.md §6), produced by the shared Rust core so every platform
/// writes the same text.
library;

import 'dart:async';
import 'dart:io';

import '../ffi/core_bridge.dart';
import '../ffi/upb_ffi_utils.dart';

/// The message for a response body the core cannot decode.
const String aetherUndecodableBodyMessage = 'Undecodable response body';

/// `HTTP <status> <IANA phrase>` (or `HTTP <status>` for an unregistered code).
String aetherHttpErrorMessage(int status) => cBridgeReadString(
  (ob, bc) => c_aether_http_error_message(status, ob, bc),
  c_aether_read_result_bytes,
);

/// `Network error: <kind>`, where [kind] is one of `offline`, `timeout`,
/// `dns`, `tls`, `aborted`; anything else reads `unknown`.
String aetherNetworkErrorMessage(String kind) => withUtf8Bytes(
  kind,
  (kp, kl) => cBridgeReadString(
    (ob, bc) => c_aether_network_error_message(kp, kl, ob, bc),
    c_aether_read_result_bytes,
  ),
);

/// The canonical message for a request that failed with [error] before any
/// response arrived.
String aetherNetworkErrorMessageFor(Object error) =>
    aetherNetworkErrorMessage(aetherNetworkErrorKind(error));

/// Classifies [error] into a canonical network error kind.
String aetherNetworkErrorKind(Object error) {
  if (error is TimeoutException) {
    return 'timeout';
  }
  if (error is HandshakeException || error is TlsException) {
    return 'tls';
  }
  if (error is SocketException) {
    final text = '${error.message} ${error.osError?.message ?? ''}'
        .toLowerCase();
    if (text.contains('host lookup') ||
        text.contains('nodename') ||
        text.contains('name or service not known') ||
        text.contains('no address associated')) {
      return 'dns';
    }
    return 'offline';
  }
  return 'unknown';
}

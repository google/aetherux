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

/// Pure-Dart FFI, binary cursor, reactive state store, security policy, and
/// lazy-scroll planning layer for `package:aether_flutter`.
///
/// Usable in standalone `dart_vm_test` targets without `dart:ui`.
library;

export 'src/ffi/core_bridge.dart';
export 'src/ffi/upb_ffi_utils.dart';
export 'src/ffi/upb_node.g.dart';
export 'src/ffi/upb_node_bridge.g.dart';
export 'src/ffi/upb_tree.dart';
export 'src/layout/lazy_scroll_planner.dart';
export 'src/network/network_client.dart';
export 'src/network/sse_client.dart';
export 'src/protocol/client_protocol.dart';
export 'src/protocol/transport_delegate.dart';
export 'src/security/route_trust.dart';
export 'src/state/observable_state_store.dart';
export 'src/state/state_write_gate.dart';
export 'src/state/storage_adapter.dart';

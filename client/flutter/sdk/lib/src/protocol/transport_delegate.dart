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

import 'client_protocol.dart';

/// Outcome of a `COMMAND_TYPE_SERVER_ACTION` request (STATE_SEMANTICS.md §6).
final class ServerActionOutcome {
  /// The request completed and its response was applied. [httpStatus] is the
  /// response's HTTP status (non-2xx only with `http_errors_succeed`).
  const ServerActionOutcome.success({required this.httpStatus})
    : ok = true,
      errorMessage = '';

  /// The request failed: [httpStatus] is the response's HTTP status (`0` when
  /// no response arrived) and [errorMessage] the canonical message
  /// (`HTTP <status> <phrase>`, `Network error: <kind>`, or
  /// `Undecodable response body`).
  const ServerActionOutcome.failure({
    required this.httpStatus,
    required this.errorMessage,
  }) : ok = false;

  /// Whether the action succeeded.
  final bool ok;

  /// The HTTP status of the response, or `0` when none arrived.
  final int httpStatus;

  /// The canonical error message (empty on success).
  final String errorMessage;
}

/// Delegate implemented by network transports (`NetworkClient`) to execute
/// server actions, declarative resource fetches, invalidations, and remote
/// route navigations.
abstract interface class TransportDelegate {
  /// Sends a `COMMAND_TYPE_SERVER_ACTION` request and, on success, applies its
  /// response body (the state envelope, or for `ACTION_RESPONSE_MODE_RAW` the
  /// body bound to the target keys) under [isTrusted].
  ///
  /// The dispatcher owns everything around the request: optimistic writes and
  /// their rollback, `error_state_key` / `<error_state_key>_status`,
  /// `response_binding`, and the `on_success` / `on_error` lists. A transport
  /// must not write those itself.
  Future<ServerActionOutcome> executeServerAction(
    ServerActionCommandPayload payload, {
    required String resolvedUrl,
    required Map<String, String> evaluatedParams,
    required bool isTrusted,
  });

  /// Fetches a resource for `COMMAND_TYPE_FETCH_RESOURCE` or a declarative
  /// `UIScreen.resources` entry and drives `resource.<id>.status` to a terminal
  /// state: applies a 2xx body (`loaded`) or records the canonical failure
  /// message with `StateStore.setResourceError` (`error`). Returns
  /// whether the resource loaded.
  Future<bool> fetchResource(
    FetchResourceCommandPayload payload, {
    required String resolvedUrl,
    required bool isTrusted,
  });

  /// Invalidates cached resources matching [tagPattern].
  Future<void> invalidateResources(
    String tagPattern, {
    required bool isTrusted,
  });

  /// Navigates to [destination] when the embedded Rust `Router` has no local
  /// static route matching [destination].
  Future<bool> navigateRemote(
    String destination, {
    required bool replace,
    required int transition,
  });
}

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

/// Signature-accurate subset of `package:http/http.dart` (import it `as http`).
///
/// In Aether, `http.post(Uri.parse(url))` from an event handler lowers to a server
/// action (`Aether.dispatchAction`): the endpoint's JSON response is a state delta
/// that the runtime applies to entity sets and state, and a non-2xx response throws.
/// `http.get(Uri.parse(url))` on an `@EntitySet` URL re-fetches that set.
library http;

class Response {
  final int statusCode;
  final String body;
  const Response(this.body, this.statusCode);
}

Future<Response> get(Uri url, {Map<String, String>? headers}) async =>
    const Response('', 200);

Future<Response> post(
  Uri url, {
  Map<String, String>? headers,
  Object? body,
}) async => const Response('', 200);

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

package com.google.aetherux.render

/**
 * A host-provided channel for server actions whose endpoint is configured as `"mobile": "grpc"` in
 * `aether_app_config.json`.
 *
 * Register one on [Grpc.transport] when the app already has a gRPC stack (grpc-java, Cronet, an
 * authenticated `ManagedChannel`, ...) that should carry these calls: it then owns TLS, auth,
 * retries and service discovery. Without one, the SDK sends the call itself as gRPC-Web over HTTP
 * (see [Grpc]).
 */
fun interface GrpcTransport {
  /**
   * Makes one unary call.
   *
   * @param grpcPath the method, `/package.Service/Method`.
   * @param requestProto the serialized `FormData` request, unframed.
   * @param headers call metadata, lowercase keys (`x-aether-platform`, `x-aether-rollback-id`,
   *   `grpc-timeout` when the endpoint sets `timeout_ms`).
   * @return the serialized `ActionResponse`, unframed.
   * @throws GrpcException for a non-OK status; any other exception counts as `UNAVAILABLE`.
   */
  suspend fun unaryCall(
    grpcPath: String,
    requestProto: ByteArray,
    headers: Map<String, String>,
  ): ByteArray
}

/** A failed gRPC call: [code] is the gRPC status code, the message becomes `error_state_key`. */
class GrpcException(val code: Int, message: String) : Exception(message)

/** Process-wide gRPC settings for server actions. */
object Grpc {
  /**
   * The host's gRPC channel, or `null` to use the built-in transport: a gRPC-Web
   * (`application/grpc-web+proto`) POST over the SDK's HTTP stack, which needs a gRPC-Web capable
   * front (Envoy, ConnectRPC, GFE, ...) in front of the service. Android's `HttpURLConnection`
   * cannot read HTTP/2 trailers, so native gRPC goes through a registered transport.
   */
  @Volatile @JvmStatic var transport: GrpcTransport? = null
}

/** Outcome of applying a gRPC server-action response through the core. */
data class GrpcActionOutcome(
  /** gRPC status code; 0 is OK, and on anything else nothing was applied. */
  val grpcStatus: Int,
  /** `grpc-message`, decoded; empty on success. */
  val grpcMessage: String,
  /** `ActionResponse.result` as the state store holds it; empty when unset. */
  val resultText: String,
  /** The key `target_binding` was written to, or `null` when it was not. */
  val effectiveTargetBinding: String?,
)

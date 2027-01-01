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

export {
  AetherHostElement,
  defineAetherHost,
  resolveSurfaceUrl,
  type AetherHostJSXAttributes,
} from './element';
export {
  AETHER_HOST_PROTOCOL_VERSION,
  DEFAULT_HANDSHAKE_TIMEOUT_MS,
  MAX_EVENT_TYPE_BYTES,
  MAX_HOST_ARG_NODES,
  MAX_HOST_ERROR_CHARS,
  MAX_HOST_FN_ID_BYTES,
  MAX_HOST_RPC_ID_LEN,
  MAX_HOST_VALUE_BYTES,
  MAX_HOST_VALUE_DEPTH,
  MAX_IN_FLIGHT_HOST_CALLS,
  cloneBoundedJson,
  type AetherHostCallContext,
  type AetherHostErrorCode,
  type AetherHostEventMap,
  type AetherHostFunction,
  type AetherHostStatus,
  type AetherHostTrust,
  type GuestToHostMessage,
  type HostToGuestMessage,
} from './protocol';

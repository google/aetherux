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

// ignore_for_file: camel_case_types, non_constant_identifier_names

@ffi.DefaultAsset('package:aether_flutter/aether_client_core_flutter')
library;

import 'dart:ffi' as ffi;

// =============================================================================
// Flutter Dart VM DL API & Async StateStore Port Glue (`client/core/flutter`)
// =============================================================================

@ffi.Native<ffi.IntPtr Function(ffi.Pointer<ffi.Void>)>(
  symbol: 'c_aether_flutter_dart_init_dl',
)
external int c_aether_flutter_dart_init_dl(ffi.Pointer<ffi.Void> data);

@ffi.Native<ffi.Uint64 Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_aether_flutter_state_store_subscribe_port',
)
external int c_aether_flutter_state_store_subscribe_port(
  int storePtr,
  int dartPort,
);

@ffi.Native<ffi.Void Function(ffi.Int64, ffi.Uint64)>(
  symbol: 'c_aether_flutter_state_store_unsubscribe_port',
)
external void c_aether_flutter_state_store_unsubscribe_port(
  int storePtr,
  int token,
);

@ffi.Native<ffi.Size Function()>(
  symbol: 'c_aether_flutter_abi_anchor',
  isLeaf: true,
)
external int c_aether_flutter_abi_anchor();

bool _dartApiDlInitialized = false;

/// Initializes the Dart Native API DL table in `libaether_client_core_flutter`
/// once per process so `Dart_PostCObject` can deliver async `StateStore`
/// frames from any native thread.
void ensureAetherDartApiDlInitialized() {
  if (_dartApiDlInitialized) {
    return;
  }
  final rc = c_aether_flutter_dart_init_dl(ffi.NativeApi.initializeApiDLData);
  if (rc != 0) {
    throw StateError(
      'c_aether_flutter_dart_init_dl failed with status $rc '
      '(incompatible Dart NativeApi DL major version).',
    );
  }
  _dartApiDlInitialized = true;
}

// =============================================================================
// Thread-Local Overflow Result Readers (`core/src/c_bridge.rs`)
// =============================================================================

@ffi.Native<ffi.Size Function(ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_read_result_bytes',
  isLeaf: true,
)
external int c_aether_read_result_bytes(
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<ffi.Size Function(ffi.Pointer<ffi.Int64>, ffi.Size)>(
  symbol: 'c_aether_take_parked_handles',
  isLeaf: true,
)
external int c_aether_take_parked_handles(
  ffi.Pointer<ffi.Int64> outBuf,
  int bufCap,
);

// =============================================================================
// AetherHostState Lifecycle & Layout Application
// =============================================================================

@ffi.Native<ffi.Int64 Function()>(symbol: 'c_aether_viewport_new')
external int c_aether_viewport_new();

@ffi.Native<ffi.Void Function(ffi.Int64)>(symbol: 'c_aether_viewport_free')
external void c_aether_viewport_free(int viewportPtr);

@ffi.Native<ffi.Int64 Function(ffi.Int64)>(
  symbol: 'c_aether_viewport_snapshot_tree',
)
external int c_aether_viewport_snapshot_tree(int viewportPtr);

@ffi.Native<ffi.Void Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_aether_viewport_bind_state_store',
)
external void c_aether_viewport_bind_state_store(int viewportPtr, int storePtr);

@ffi.Native<ffi.Void Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_aether_viewport_bind_layout_cache',
)
external void c_aether_viewport_bind_layout_cache(
  int viewportPtr,
  int cachePtr,
);

@ffi.Native<ffi.Void Function(ffi.Int64, ffi.Uint64)>(
  symbol: 'c_aether_viewport_set_native_asset_scope',
  isLeaf: true,
)
external void c_aether_viewport_set_native_asset_scope(
  int viewportPtr,
  int scope,
);

@ffi.Native<
  ffi.Int32 Function(
    ffi.Int64,
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_viewport_apply_layout')
external int c_aether_viewport_apply_layout(
  int viewportPtr,
  int storePtr,
  ffi.Pointer<ffi.Uint8> bytesPtr,
  int bytesLen,
  ffi.Pointer<ffi.Uint8> errOut,
  int errCap,
);

@ffi.Native<ffi.Size Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_viewport_title',
  isLeaf: true,
)
external int c_aether_viewport_title(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<ffi.Size Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_viewport_script_module',
  isLeaf: true,
)
external int c_aether_viewport_script_module(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Int32 Function(ffi.Int64, ffi.Uint8, ffi.Pointer<ffi.Int64>, ffi.Size)
>(symbol: 'c_aether_viewport_apply_color_scheme')
external int c_aether_viewport_apply_color_scheme(
  int viewportPtr,
  int dark,
  ffi.Pointer<ffi.Int64> outHandles,
  int outCap,
);

@ffi.Native<
  ffi.Int32 Function(ffi.Int64, ffi.Uint8, ffi.Pointer<ffi.Int64>, ffi.Size)
>(symbol: 'c_aether_viewport_apply_contrast')
external int c_aether_viewport_apply_contrast(
  int viewportPtr,
  int high,
  ffi.Pointer<ffi.Int64> outHandles,
  int outCap,
);

@ffi.Native<
  ffi.Int32 Function(
    ffi.Int64,
    ffi.Int64,
    ffi.Int64,
    ffi.Pointer<ffi.Int64>,
    ffi.Size,
  )
>(symbol: 'c_aether_viewport_inherit_text_from')
external int c_aether_viewport_inherit_text_from(
  int viewportPtr,
  int parentViewportPtr,
  int nodeHandle,
  ffi.Pointer<ffi.Int64> outHandles,
  int outCap,
);

@ffi.Native<
  ffi.Int64 Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_viewport_get_theme_variable', isLeaf: true)
external int c_aether_viewport_get_theme_variable(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> keyPtr,
  int keyLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Void Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_viewport_set_theme_variable', isLeaf: true)
external void c_aether_viewport_set_theme_variable(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> keyPtr,
  int keyLen,
  ffi.Pointer<ffi.Uint8> valPtr,
  int valLen,
);

// =============================================================================
// LayoutCache Lifecycle
// =============================================================================

@ffi.Native<ffi.Int64 Function()>(symbol: 'c_aether_layout_cache_new')
external int c_aether_layout_cache_new();

@ffi.Native<ffi.Int64 Function(ffi.Int64)>(
  symbol: 'c_aether_layout_cache_retain',
)
external int c_aether_layout_cache_retain(int cachePtr);

@ffi.Native<ffi.Void Function(ffi.Int64)>(symbol: 'c_aether_layout_cache_free')
external void c_aether_layout_cache_free(int cachePtr);

// =============================================================================
// StateStore Lifecycle, Operations & Trust Gate
// =============================================================================

@ffi.Native<ffi.Int64 Function()>(symbol: 'c_aether_state_store_new')
external int c_aether_state_store_new();

@ffi.Native<ffi.Int64 Function(ffi.Int64)>(
  symbol: 'c_aether_state_store_retain',
)
external int c_aether_state_store_retain(int storePtr);

@ffi.Native<ffi.Void Function(ffi.Int64)>(symbol: 'c_aether_state_store_free')
external void c_aether_state_store_free(int storePtr);

@ffi.Native<
  ffi.IntPtr Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_state_store_get')
external int c_aether_state_store_get(
  int storePtr,
  ffi.Pointer<ffi.Uint8> keyPtr,
  int keyLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Void Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_state_store_set')
external void c_aether_state_store_set(
  int storePtr,
  ffi.Pointer<ffi.Uint8> keyPtr,
  int keyLen,
  ffi.Pointer<ffi.Uint8> valPtr,
  int valLen,
);

@ffi.Native<
  ffi.Void Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_state_store_append_state_string')
external void c_aether_state_store_append_state_string(
  int storePtr,
  ffi.Pointer<ffi.Uint8> keyPtr,
  int keyLen,
  ffi.Pointer<ffi.Uint8> chunkPtr,
  int chunkLen,
);

@ffi.Native<ffi.Void Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_state_store_remove',
)
external void c_aether_state_store_remove(
  int storePtr,
  ffi.Pointer<ffi.Uint8> keyPtr,
  int keyLen,
);

@ffi.Native<ffi.Void Function(ffi.Int64)>(
  symbol: 'c_aether_state_store_begin_batch',
)
external void c_aether_state_store_begin_batch(int storePtr);

@ffi.Native<ffi.Void Function(ffi.Int64)>(
  symbol: 'c_aether_state_store_commit_batch',
)
external void c_aether_state_store_commit_batch(int storePtr);

@ffi.Native<ffi.Void Function(ffi.Int64, ffi.Uint8)>(
  symbol: 'c_aether_state_store_set_route_trusted',
)
external void c_aether_state_store_set_route_trusted(int storePtr, int trusted);

@ffi.Native<ffi.Uint8 Function(ffi.Int64)>(
  symbol: 'c_aether_state_store_is_route_trusted',
  isLeaf: true,
)
external int c_aether_state_store_is_route_trusted(int storePtr);

@ffi.Native<
  ffi.Uint8 Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_state_store_emit_host_event')
external int c_aether_state_store_emit_host_event(
  int storePtr,
  ffi.Pointer<ffi.Uint8> typePtr,
  int typeLen,
  ffi.Pointer<ffi.Uint8> payloadPtr,
  int payloadLen,
);

@ffi.Native<ffi.Void Function(ffi.Int64)>(
  symbol: 'c_aether_state_store_refuse_host_events',
)
external void c_aether_state_store_refuse_host_events(int storePtr);

@ffi.Native<
  ffi.IntPtr Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Int32,
    ffi.Uint8,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_state_store_write_gated')
external int c_aether_state_store_write_gated(
  int storePtr,
  ffi.Pointer<ffi.Uint8> keyPtr,
  int keyLen,
  ffi.Pointer<ffi.Uint8> valPtr,
  int valLen,
  int source,
  int isTrusted,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.IntPtr Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Uint8,
    ffi.Int32,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_gated_state_key', isLeaf: true)
external int c_aether_gated_state_key(
  ffi.Pointer<ffi.Uint8> keyPtr,
  int keyLen,
  int isTrusted,
  int source,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Uint8,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_control_read_key', isLeaf: true)
external int c_aether_control_read_key(
  ffi.Pointer<ffi.Uint8> keyPtr,
  int keyLen,
  int isTrusted,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<ffi.Void Function(ffi.Int64)>(
  symbol: 'c_aether_state_store_purge_sandbox',
)
external void c_aether_state_store_purge_sandbox(int storePtr);

@ffi.Native<ffi.Size Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_state_store_reset_route',
)
external int c_aether_state_store_reset_route(
  int storePtr,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Uint8 Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Uint8,
  )
>(symbol: 'c_aether_state_store_apply_server_action_response')
external int c_aether_state_store_apply_server_action_response(
  int storePtr,
  ffi.Pointer<ffi.Uint8> contentTypePtr,
  int contentTypeLen,
  ffi.Pointer<ffi.Uint8> bodyPtr,
  int bodyLen,
  ffi.Pointer<ffi.Uint8> targetKeyPtr,
  int targetKeyLen,
  ffi.Pointer<ffi.Uint8> targetBindingPtr,
  int targetBindingLen,
  int isTrusted,
);

@ffi.Native<
  ffi.Uint8 Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size, ffi.Uint8)
>(symbol: 'c_aether_state_store_apply_push_json')
external int c_aether_state_store_apply_push_json(
  int storePtr,
  ffi.Pointer<ffi.Uint8> jsonPtr,
  int jsonLen,
  int isTrusted,
);

@ffi.Native<
  ffi.Uint8 Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size, ffi.Uint8)
>(symbol: 'c_aether_state_store_apply_push_json_batch')
external int c_aether_state_store_apply_push_json_batch(
  int storePtr,
  ffi.Pointer<ffi.Uint8> bufPtr,
  int bufLen,
  int isTrusted,
);

@ffi.Native<ffi.Void Function(ffi.Int64)>(
  symbol: 'c_aether_state_store_reset_notification_tap_history',
)
external void c_aether_state_store_reset_notification_tap_history(int storePtr);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Uint8,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_state_store_evaluate_notification_tap')
external int c_aether_state_store_evaluate_notification_tap(
  int storePtr,
  ffi.Pointer<ffi.Uint8> payloadPtr,
  int payloadLen,
  ffi.Pointer<ffi.Uint8> routesNulPtr,
  int routesNulLen,
  int coldStart,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Uint8 Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size, ffi.Int64)
>(symbol: 'c_aether_state_store_apply_auth_snapshot_json')
external int c_aether_state_store_apply_auth_snapshot_json(
  int storePtr,
  ffi.Pointer<ffi.Uint8> jsonPtr,
  int jsonLen,
  int cachePtr,
);

@ffi.Native<ffi.Void Function(ffi.Int64)>(
  symbol: 'c_aether_state_store_mark_auth_signed_out',
)
external void c_aether_state_store_mark_auth_signed_out(int storePtr);

@ffi.Native<
  ffi.Void Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size, ffi.Uint8)
>(symbol: 'c_aether_state_store_publish_notifications_state')
external void c_aether_state_store_publish_notifications_state(
  int storePtr,
  ffi.Pointer<ffi.Uint8> permPtr,
  int permLen,
  int registered,
);

@ffi.Native<
  ffi.Uint8 Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_state_store_rename_entity_mutation')
external int c_aether_state_store_rename_entity_mutation(
  int storePtr,
  ffi.Pointer<ffi.Uint8> fromPtr,
  int fromLen,
  ffi.Pointer<ffi.Uint8> toPtr,
  int toLen,
);

@ffi.Native<
  ffi.IntPtr Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_state_store_get_json')
external int c_aether_state_store_get_json(
  int storePtr,
  ffi.Pointer<ffi.Uint8> keyPtr,
  int keyLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Uint8 Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_state_store_set_json')
external int c_aether_state_store_set_json(
  int storePtr,
  ffi.Pointer<ffi.Uint8> keyPtr,
  int keyLen,
  ffi.Pointer<ffi.Uint8> jsonPtr,
  int jsonLen,
);

@ffi.Native<
  ffi.Uint8 Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Int32,
    ffi.Uint8,
  )
>(symbol: 'c_aether_state_store_apply_delta_bytes')
external int c_aether_state_store_apply_delta_bytes(
  int storePtr,
  ffi.Pointer<ffi.Uint8> bytesPtr,
  int bytesLen,
  int source,
  int isTrusted,
);

@ffi.Native<
  ffi.Void Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_state_store_register_resource')
external void c_aether_state_store_register_resource(
  int storePtr,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
  ffi.Pointer<ffi.Uint8> appendKeyPtr,
  int appendKeyLen,
  ffi.Pointer<ffi.Uint8> cursorKeyPtr,
  int cursorKeyLen,
);

@ffi.Native<
  ffi.Int32 Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Uint8,
  )
>(symbol: 'c_aether_state_store_apply_resource_response')
external int c_aether_state_store_apply_resource_response(
  int storePtr,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
  ffi.Pointer<ffi.Uint8> contentTypePtr,
  int contentTypeLen,
  ffi.Pointer<ffi.Uint8> bodyPtr,
  int bodyLen,
  int isTrusted,
);

@ffi.Native<
  ffi.Uint8 Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size, ffi.Uint8)
>(symbol: 'c_aether_state_store_apply_json_state_delta')
external int c_aether_state_store_apply_json_state_delta(
  int storePtr,
  ffi.Pointer<ffi.Uint8> jsonPtr,
  int jsonLen,
  int isTrusted,
);

@ffi.Native<ffi.Size Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_state_store_registered_resource_ids_to_fetch_on_mount',
)
external int c_aether_state_store_registered_resource_ids_to_fetch_on_mount(
  int storePtr,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.IntPtr Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_state_store_resolve_registered_resource_url')
external int c_aether_state_store_resolve_registered_resource_url(
  int storePtr,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_state_store_resources_to_refetch_for_changed_keys')
external int c_aether_state_store_resources_to_refetch_for_changed_keys(
  int storePtr,
  ffi.Pointer<ffi.Uint8> keysNulPtr,
  int keysNulLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_state_store_matched_registered_resource_ids')
external int c_aether_state_store_matched_registered_resource_ids(
  int storePtr,
  ffi.Pointer<ffi.Uint8> patternPtr,
  int patternLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Void Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size, ffi.Uint8)
>(symbol: 'c_aether_state_store_set_resource_loading')
external void c_aether_state_store_set_resource_loading(
  int storePtr,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
  int isLoading,
);

@ffi.Native<
  ffi.Void Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_state_store_set_resource_error')
external void c_aether_state_store_set_resource_error(
  int storePtr,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
  ffi.Pointer<ffi.Uint8> errPtr,
  int errLen,
);

@ffi.Native<ffi.Uint8 Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_state_store_hydrate_entity_set_from_arena',
)
external int c_aether_state_store_hydrate_entity_set_from_arena(
  int storePtr,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
);

@ffi.Native<ffi.Uint8 Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_state_store_rollback_entity_mutation',
)
external int c_aether_state_store_rollback_entity_mutation(
  int storePtr,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
);

@ffi.Native<ffi.Uint8 Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_state_store_commit_entity_mutation',
)
external int c_aether_state_store_commit_entity_mutation(
  int storePtr,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
);

@ffi.Native<ffi.Uint64 Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_state_store_resource_stale_time_ms',
)
external int c_aether_state_store_resource_stale_time_ms(
  int storePtr,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
);

@ffi.Native<ffi.Size Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_state_store_poll_changed_keys',
)
external int c_aether_state_store_poll_changed_keys(
  int storePtr,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Uint32 Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size, ffi.Uint8)
>(symbol: 'c_aether_state_store_apply_entity_patches')
external int c_aether_state_store_apply_entity_patches(
  int storePtr,
  ffi.Pointer<ffi.Uint8> paramsPtr,
  int paramsLen,
  int isTrusted,
);

@ffi.Native<ffi.Size Function(ffi.Int32, ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_http_error_message',
  isLeaf: true,
)
external int c_aether_http_error_message(
  int status,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_network_error_message', isLeaf: true)
external int c_aether_network_error_message(
  ffi.Pointer<ffi.Uint8> kindPtr,
  int kindLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

// =============================================================================
// AotEngine & Router
// =============================================================================

@ffi.Native<ffi.Int64 Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_aether_aot_engine_new',
)
external int c_aether_aot_engine_new(int storePtr, int cachePtr);

@ffi.Native<ffi.Int64 Function(ffi.Int64)>(symbol: 'c_aether_aot_engine_retain')
external int c_aether_aot_engine_retain(int enginePtr);

@ffi.Native<ffi.Void Function(ffi.Int64)>(symbol: 'c_aether_aot_engine_free')
external void c_aether_aot_engine_free(int enginePtr);

@ffi.Native<
  ffi.Void Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Double,
    ffi.Double,
    ffi.Double,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_aot_update_environment')
external void c_aether_aot_update_environment(
  int enginePtr,
  ffi.Pointer<ffi.Uint8> schemePtr,
  int schemeLen,
  double fontScale,
  double viewportWidth,
  double viewportHeight,
  ffi.Pointer<ffi.Uint8> platformPtr,
  int platformLen,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_aot_evaluate_ast')
external int c_aether_aot_evaluate_ast(
  int enginePtr,
  ffi.Pointer<ffi.Uint8> astPtr,
  int astLen,
  ffi.Pointer<ffi.Uint8> scopePtr,
  int scopeLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_aot_evaluate_state_writes')
external int c_aether_aot_evaluate_state_writes(
  int enginePtr,
  ffi.Pointer<ffi.Uint8> astPtr,
  int astLen,
  ffi.Pointer<ffi.Uint8> scopePtr,
  int scopeLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_aot_resolve_commands_ref')
external int c_aether_aot_resolve_commands_ref(
  int enginePtr,
  ffi.Pointer<ffi.Uint8> astPtr,
  int astLen,
  ffi.Pointer<ffi.Uint8> scopePtr,
  int scopeLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_aot_row_scope_with_binding')
external int c_aether_aot_row_scope_with_binding(
  int enginePtr,
  ffi.Pointer<ffi.Uint8> scopePtr,
  int scopeLen,
  ffi.Pointer<ffi.Uint8> namePtr,
  int nameLen,
  ffi.Pointer<ffi.Uint8> astPtr,
  int astLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_aot_row_scopes_for_each')
external int c_aether_aot_row_scopes_for_each(
  int enginePtr,
  ffi.Pointer<ffi.Uint8> scopePtr,
  int scopeLen,
  ffi.Pointer<ffi.Uint8> listAstPtr,
  int listAstLen,
  ffi.Pointer<ffi.Uint8> itemPtr,
  int itemLen,
  ffi.Pointer<ffi.Uint8> indexPtr,
  int indexLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<ffi.Void Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_aether_aot_run_state_derivation',
)
external void c_aether_aot_run_state_derivation(int enginePtr, int viewportPtr);

@ffi.Native<
  ffi.IntPtr Function(
    ffi.Int64,
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_aot_run_state_derivation_in_namespace')
external int c_aether_aot_run_state_derivation_in_namespace(
  int enginePtr,
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> nsPtr,
  int nsLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.IntPtr Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Uint8,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_aot_evaluate_script_sandboxed')
external int c_aether_aot_evaluate_script_sandboxed(
  int enginePtr,
  ffi.Pointer<ffi.Uint8> scriptPtr,
  int scriptLen,
  ffi.Pointer<ffi.Uint8> nsPtr,
  int nsLen,
  int isTrusted,
  ffi.Pointer<ffi.Uint8> rpcNulPtr,
  int rpcNulLen,
  ffi.Pointer<ffi.Uint8> scopePtr,
  int scopeLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.IntPtr Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Uint8,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_aot_load_js_bundle')
external int c_aether_aot_load_js_bundle(
  int enginePtr,
  ffi.Pointer<ffi.Uint8> scriptPtr,
  int scriptLen,
  ffi.Pointer<ffi.Uint8> nsPtr,
  int nsLen,
  int isTrusted,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<ffi.Int64 Function(ffi.Int64)>(symbol: 'c_aether_aot_get_router')
external int c_aether_aot_get_router(int enginePtr);

@ffi.Native<ffi.Int64 Function(ffi.Int64)>(symbol: 'c_aether_router_retain')
external int c_aether_router_retain(int routerPtr);

@ffi.Native<ffi.Void Function(ffi.Int64)>(symbol: 'c_aether_router_free')
external void c_aether_router_free(int routerPtr);

@ffi.Native<
  ffi.Void Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_router_register_route')
external void c_aether_router_register_route(
  int routerPtr,
  ffi.Pointer<ffi.Uint8> pathPtr,
  int pathLen,
  ffi.Pointer<ffi.Uint8> bytesPtr,
  int bytesLen,
);

@ffi.Native<ffi.Void Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_router_seed_root',
)
external void c_aether_router_seed_root(
  int routerPtr,
  ffi.Pointer<ffi.Uint8> pathPtr,
  int pathLen,
);

@ffi.Native<
  ffi.Uint8 Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Int32,
    ffi.Uint8,
  )
>(symbol: 'c_aether_router_navigate')
external int c_aether_router_navigate(
  int routerPtr,
  ffi.Pointer<ffi.Uint8> pathPtr,
  int pathLen,
  ffi.Pointer<ffi.Uint8> paramsNulPtr,
  int paramsNulLen,
  int transition,
  int replace,
);

@ffi.Native<ffi.Uint8 Function(ffi.Int64)>(symbol: 'c_aether_router_pop')
external int c_aether_router_pop(int routerPtr);

@ffi.Native<ffi.Uint8 Function(ffi.Int64)>(symbol: 'c_aether_router_reload')
external int c_aether_router_reload(int routerPtr);

@ffi.Native<ffi.Size Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_router_poll_commands',
)
external int c_aether_router_poll_commands(
  int routerPtr,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

// =============================================================================
// Native Assets, Tokens, Proto-to-Cursor & Formatting Helpers
// =============================================================================

@ffi.Native<ffi.Void Function(ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_set_native_platform',
)
external void c_aether_set_native_platform(
  ffi.Pointer<ffi.Uint8> platformPtr,
  int platformLen,
);

@ffi.Native<ffi.Uint8 Function(ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_load_native_seed',
)
external int c_aether_load_native_seed(
  ffi.Pointer<ffi.Uint8> bytesPtr,
  int bytesLen,
);

@ffi.Native<ffi.Uint8 Function(ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_load_style_table_bytes',
)
external int c_aether_load_style_table_bytes(
  ffi.Pointer<ffi.Uint8> bytesPtr,
  int bytesLen,
);

@ffi.Native<ffi.Uint8 Function(ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_load_tokens_bytes',
)
external int c_aether_load_tokens_bytes(
  ffi.Pointer<ffi.Uint8> bytesPtr,
  int bytesLen,
);

@ffi.Native<
  ffi.Uint8 Function(
    ffi.Uint64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_ingest_fetched_native_asset')
external int c_aether_ingest_fetched_native_asset(
  int scope,
  ffi.Pointer<ffi.Uint8> kindPtr,
  int kindLen,
  ffi.Pointer<ffi.Uint8> hashPtr,
  int hashLen,
  ffi.Pointer<ffi.Uint8> bytesPtr,
  int bytesLen,
);

@ffi.Native<ffi.Size Function(ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_native_asset_headers',
)
external int c_aether_native_asset_headers(
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_native_assets_to_fetch')
external int c_aether_native_assets_to_fetch(
  ffi.Pointer<ffi.Uint8> layoutPtr,
  int layoutLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

/// The URL path of a route's `.pb` page under a base path
/// (`aether_common::route_url`).
@ffi.Native<
  ffi.Size Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_route_url')
external int c_aether_route_url(
  ffi.Pointer<ffi.Uint8> routePtr,
  int routeLen,
  ffi.Pointer<ffi.Uint8> basePtr,
  int baseLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

/// A `LayoutResponse`'s normalized `base_path` (`sys.base_path`).
@ffi.Native<
  ffi.Size Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_layout_base_path')
external int c_aether_layout_base_path(
  ffi.Pointer<ffi.Uint8> layoutPtr,
  int layoutLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<ffi.Uint64 Function()>(
  symbol: 'c_aether_token_generation',
  isLeaf: true,
)
external int c_aether_token_generation();

@ffi.Native<
  ffi.Int64 Function(ffi.Pointer<ffi.Uint8>, ffi.Size, ffi.Uint8, ffi.Uint8)
>(symbol: 'c_aether_resolve_color_for_theme', isLeaf: true)
external int c_aether_resolve_color_for_theme(
  ffi.Pointer<ffi.Uint8> keyPtr,
  int keyLen,
  int dark,
  int highContrast,
);

@ffi.Native<ffi.Double Function(ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_resolve_dimension_dp',
  isLeaf: true,
)
external double c_aether_resolve_dimension_dp(
  ffi.Pointer<ffi.Uint8> keyPtr,
  int keyLen,
);

@ffi.Native<ffi.Int32 Function(ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_resolve_material_token_key',
  isLeaf: true,
)
external int c_aether_resolve_material_token_key(
  ffi.Pointer<ffi.Uint8> keyPtr,
  int keyLen,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_resolve_string_token_key', isLeaf: true)
external int c_aether_resolve_string_token_key(
  ffi.Pointer<ffi.Uint8> keyPtr,
  int keyLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_resolve_material_icon', isLeaf: true)
external int c_aether_resolve_material_icon(
  ffi.Pointer<ffi.Uint8> namePtr,
  int nameLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<ffi.Int32 Function(ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_icon_flags',
  isLeaf: true,
)
external int c_aether_icon_flags(ffi.Pointer<ffi.Uint8> namePtr, int nameLen);

@ffi.Native<ffi.Uint8 Function(ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_load_icon_bundle_bytes',
)
external int c_aether_load_icon_bundle_bytes(
  ffi.Pointer<ffi.Uint8> bytesPtr,
  int bytesLen,
);

@ffi.Native<ffi.Void Function()>(symbol: 'c_aether_clear_icon_bundle')
external void c_aether_clear_icon_bundle();

@ffi.Native<ffi.Uint64 Function()>(
  symbol: 'c_aether_icon_bundle_generation',
  isLeaf: true,
)
external int c_aether_icon_bundle_generation();

@ffi.Native<
  ffi.Size Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Int32,
    ffi.Int32,
    ffi.Int32,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_icon_glyph')
external int c_aether_icon_glyph(
  ffi.Pointer<ffi.Uint8> namePtr,
  int nameLen,
  int fill,
  int weight,
  int platform,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.IntPtr Function(
    ffi.Int32,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_proto_to_cursor')
external int c_aether_proto_to_cursor(
  int kind,
  ffi.Pointer<ffi.Uint8> bytesPtr,
  int bytesLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.IntPtr Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_expr_reads')
external int c_aether_expr_reads(
  ffi.Pointer<ffi.Uint8> astPtr,
  int astLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<ffi.Size Function(ffi.Double, ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_js_number_to_string',
  isLeaf: true,
)
external int c_aether_js_number_to_string(
  double value,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.IntPtr Function(
    ffi.Int32,
    ffi.Int32,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_prepare_server_action_request')
external int c_aether_prepare_server_action_request(
  int transport,
  int encType,
  ffi.Pointer<ffi.Uint8> actionPtr,
  int actionLen,
  ffi.Pointer<ffi.Uint8> rollbackPtr,
  int rollbackLen,
  ffi.Pointer<ffi.Uint8> paramsNulPtr,
  int paramsNulLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

/// `c_aether_patch_host_payload`: a typed host-command payload with its
/// evaluated args (NUL-paired `key\0value\0...`) written in; `< 0` to pass the
/// payload as authored.
@ffi.Native<
  ffi.IntPtr Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_patch_host_payload')
external int c_aether_patch_host_payload(
  ffi.Pointer<ffi.Uint8> typePtr,
  int typeLen,
  ffi.Pointer<ffi.Uint8> payloadPtr,
  int payloadLen,
  ffi.Pointer<ffi.Uint8> argsNulPtr,
  int argsNulLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

/// `c_aether_load_proto_schema_table_bytes`: registers a serialized
/// `ProtoSchemaTable`; `1` when the bytes parsed.
@ffi.Native<ffi.Uint8 Function(ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_load_proto_schema_table_bytes',
)
external int c_aether_load_proto_schema_table_bytes(
  ffi.Pointer<ffi.Uint8> bytesPtr,
  int bytesLen,
);

// =============================================================================
// CSS Flexbox / Overlay Layout Solver C-ABI (`layout_ffi` / `c_bridge.rs`)
// =============================================================================

/// Mirrors `#[repr(C)] pub struct CLayoutWireInput` in `core/src/c_bridge.rs`.
final class CLayoutWireInput extends ffi.Struct {
  @ffi.Int32()
  external int runMode;

  @ffi.Float()
  external double knownW;

  @ffi.Float()
  external double knownH;

  @ffi.Int32()
  external int availWKind;

  @ffi.Float()
  external double availW;

  @ffi.Int32()
  external int availHKind;

  @ffi.Float()
  external double availH;

  @ffi.Float()
  external double parentW;

  @ffi.Float()
  external double parentH;

  @ffi.Float()
  external double minW;

  @ffi.Float()
  external double minH;

  @ffi.Int32()
  external int sizingMode;
}

typedef CLayoutMeasureCallbackNative = ffi.Int32 Function(
  ffi.Pointer<ffi.Void> ctx,
  ffi.Int32 childIndex,
  ffi.Pointer<CLayoutWireInput> input,
  ffi.Pointer<ffi.Float> outW,
  ffi.Pointer<ffi.Float> outH,
);

typedef CLayoutBaselineCallbackNative = ffi.Int32 Function(
  ffi.Pointer<ffi.Void> ctx,
  ffi.Int32 childIndex,
  ffi.Float width,
  ffi.Float height,
  ffi.Pointer<ffi.Float> outBaseline,
);

@ffi.Native<
  ffi.Int32 Function(ffi.Int64, ffi.Int64, ffi.Pointer<ffi.Int64>, ffi.Size)
>(symbol: 'c_aether_layout_children', isLeaf: true)
external int c_aether_layout_children(
  int viewportPtr,
  int handle,
  ffi.Pointer<ffi.Int64> outPairs,
  int outCapI64s,
);

@ffi.Native<
  ffi.Int32 Function(ffi.Int64, ffi.Int64, ffi.Float, ffi.Pointer<ffi.Float>)
>(symbol: 'c_aether_layout_insets', isLeaf: true)
external int c_aether_layout_insets(
  int viewportPtr,
  int handle,
  double cbWidth,
  ffi.Pointer<ffi.Float> out4F32s,
);

@ffi.Native<ffi.Void Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_aether_layout_mark_dirty',
  isLeaf: true,
)
external void c_aether_layout_mark_dirty(int viewportPtr, int handle);

/// Solves CSS Flexbox / Overlay layout via Taffy. Must NOT be `isLeaf: true`
/// because Rust invokes `measureCb` / `baselineCb` (`NativeCallable.isolateLocal`)
/// synchronously on the calling isolate thread.
@ffi.Native<
  ffi.Int32 Function(
    ffi.Int64,
    ffi.Int64,
    ffi.Pointer<CLayoutWireInput>,
    ffi.Pointer<ffi.Void>,
    ffi.Pointer<ffi.NativeFunction<CLayoutMeasureCallbackNative>>,
    ffi.Pointer<ffi.NativeFunction<CLayoutBaselineCallbackNative>>,
    ffi.Pointer<ffi.Float>,
    ffi.Size,
  )
>(symbol: 'c_aether_layout_solve')
external int c_aether_layout_solve(
  int viewportPtr,
  int handle,
  ffi.Pointer<CLayoutWireInput> input,
  ffi.Pointer<ffi.Void> ctx,
  ffi.Pointer<ffi.NativeFunction<CLayoutMeasureCallbackNative>> measureCb,
  ffi.Pointer<ffi.NativeFunction<CLayoutBaselineCallbackNative>> baselineCb,
  ffi.Pointer<ffi.Float> outFloats,
  int outLen,
);

@ffi.Native<ffi.Size Function(ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_app_fonts_encoded',
  isLeaf: true,
)
external int c_aether_app_fonts_encoded(
  ffi.Pointer<ffi.Uint8> outPtr,
  int outCap,
);

@ffi.Native<ffi.Uint64 Function()>(
  symbol: 'c_aether_app_fonts_generation',
  isLeaf: true,
)
external int c_aether_app_fonts_generation();

@ffi.Native<
  ffi.Int32 Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Int32,
    ffi.Int32,
    ffi.Uint8,
  )
>(symbol: 'c_aether_register_app_font_face', isLeaf: true)
external int c_aether_register_app_font_face(
  ffi.Pointer<ffi.Uint8> pathPtr,
  int pathLen,
  ffi.Pointer<ffi.Uint8> familyPtr,
  int familyLen,
  int weight,
  int maxWeight,
  int italic,
);

@ffi.Native<ffi.Uint8 Function()>(
  symbol: 'c_aether_install_registered_font_fallback',
  isLeaf: true,
)
external int c_aether_install_registered_font_fallback();

@ffi.Native<ffi.Uint8 Function(ffi.Int64)>(
  symbol: 'c_aether_viewport_lifecycle_has_scopes',
  isLeaf: true,
)
external int c_aether_viewport_lifecycle_has_scopes(int viewportPtr);

@ffi.Native<
  ffi.Size Function(ffi.Int64, ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)
>(symbol: 'c_aether_viewport_lifecycle_pass', isLeaf: true)
external int c_aether_viewport_lifecycle_pass(
  int viewportPtr,
  int storePtr,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<ffi.Size Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_viewport_lifecycle_leave',
  isLeaf: true,
)
external int c_aether_viewport_lifecycle_leave(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

// =============================================================================
// MCP App Embeds (`core/src/mcp_apps.rs`) & Agent Tools (`UIScreen.agent_tools`)
// =============================================================================

@ffi.Native<ffi.Uint8 Function(ffi.Int64)>(
  symbol: 'c_aether_viewport_mcp_app_has_embeds',
  isLeaf: true,
)
external int c_aether_viewport_mcp_app_has_embeds(int viewportPtr);

@ffi.Native<ffi.Size Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_viewport_mcp_app_embeds',
  isLeaf: true,
)
external int c_aether_viewport_mcp_app_embeds(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_viewport_mcp_app_uri', isLeaf: true)
external int c_aether_viewport_mcp_app_uri(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
  int storePtr,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_viewport_mcp_app_actions', isLeaf: true)
external int c_aether_viewport_mcp_app_actions(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
  ffi.Pointer<ffi.Uint8> triggerPtr,
  int triggerLen,
  ffi.Pointer<ffi.Uint8> eventJsonPtr,
  int eventJsonLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_viewport_mcp_app_reset_session', isLeaf: true)
external int c_aether_viewport_mcp_app_reset_session(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_viewport_mcp_app_handle_message', isLeaf: true)
external int c_aether_viewport_mcp_app_handle_message(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
  ffi.Pointer<ffi.Uint8> messagePtr,
  int messageLen,
  ffi.Pointer<ffi.Uint8> themePtr,
  int themeLen,
  ffi.Pointer<ffi.Uint8> clientVersionPtr,
  int clientVersionLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_viewport_mcp_app_complete_tool_call', isLeaf: true)
external int c_aether_viewport_mcp_app_complete_tool_call(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
  int storePtr,
  ffi.Pointer<ffi.Uint8> toolCallIdPtr,
  int toolCallIdLen,
  ffi.Pointer<ffi.Uint8> eventJsonPtr,
  int eventJsonLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_viewport_mcp_app_pending_notifications', isLeaf: true)
external int c_aether_viewport_mcp_app_pending_notifications(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
  int storePtr,
  ffi.Pointer<ffi.Uint8> themePtr,
  int themeLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_mcp_app_resolve_request_url', isLeaf: true)
external int c_aether_mcp_app_resolve_request_url(
  ffi.Pointer<ffi.Uint8> baseUrlPtr,
  int baseUrlLen,
  ffi.Pointer<ffi.Uint8> uriPtr,
  int uriLen,
  ffi.Pointer<ffi.Uint8> serverPtr,
  int serverLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

/// The length header of a streamed layout's next frame (`layout_stream_frame_header`) from the
/// first `prefixLen` bytes held (only 10 are read): `-1` incomplete, `-2` malformed, otherwise
/// `(headerLen << 32) | payloadLen`.
@ffi.Native<ffi.Int64 Function(ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_layout_stream_frame_header',
  isLeaf: true,
)
external int c_aether_layout_stream_frame_header(
  ffi.Pointer<ffi.Uint8> prefixPtr,
  int prefixLen,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Int32,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Uint8,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_mcp_app_validate_resolution', isLeaf: true)
external int c_aether_mcp_app_validate_resolution(
  ffi.Pointer<ffi.Uint8> bodyPtr,
  int bodyLen,
  int status,
  ffi.Pointer<ffi.Uint8> baseUrlPtr,
  int baseUrlLen,
  int fromHostFunction,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_viewport_mcp_app_accept', isLeaf: true)
external int c_aether_viewport_mcp_app_accept(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_mcp_app_resolve_request_url_with_accept', isLeaf: true)
external int c_aether_mcp_app_resolve_request_url_with_accept(
  ffi.Pointer<ffi.Uint8> baseUrlPtr,
  int baseUrlLen,
  ffi.Pointer<ffi.Uint8> uriPtr,
  int uriLen,
  ffi.Pointer<ffi.Uint8> serverPtr,
  int serverLen,
  ffi.Pointer<ffi.Uint8> acceptPtr,
  int acceptLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Int32,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Uint8,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_mcp_app_validate_resolution_with_accept', isLeaf: true)
external int c_aether_mcp_app_validate_resolution_with_accept(
  ffi.Pointer<ffi.Uint8> bodyPtr,
  int bodyLen,
  int status,
  ffi.Pointer<ffi.Uint8> baseUrlPtr,
  int baseUrlLen,
  int fromHostFunction,
  ffi.Pointer<ffi.Uint8> acceptPtr,
  int acceptLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Uint8 Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_mcp_app_check_connect_url', isLeaf: true)
external int c_aether_mcp_app_check_connect_url(
  ffi.Pointer<ffi.Uint8> urlPtr,
  int urlLen,
  ffi.Pointer<ffi.Uint8> domainsNulPtr,
  int domainsNulLen,
);

@ffi.Native<
  ffi.Void Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Int64,
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Uint8,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_viewport_mcp_app_init_guest_store')
external void c_aether_viewport_mcp_app_init_guest_store(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
  int parentStorePtr,
  int guestStorePtr,
  ffi.Pointer<ffi.Uint8> nsPtr,
  int nsLen,
  ffi.Pointer<ffi.Uint8> themePtr,
  int themeLen,
  int trusted,
  ffi.Pointer<ffi.Uint8> domainsNulPtr,
  int domainsNulLen,
);

@ffi.Native<
  ffi.Uint8 Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Int64,
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_viewport_mcp_app_sync_guest_store')
external int c_aether_viewport_mcp_app_sync_guest_store(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
  int parentStorePtr,
  int guestStorePtr,
  ffi.Pointer<ffi.Uint8> themePtr,
  int themeLen,
);

@ffi.Native<ffi.Uint8 Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_state_store_mcp_app_is_connect_allowed',
  isLeaf: true,
)
external int c_aether_state_store_mcp_app_is_connect_allowed(
  int storePtr,
  ffi.Pointer<ffi.Uint8> urlPtr,
  int urlLen,
);

@ffi.Native<ffi.Size Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_state_store_mcp_app_drain_guest_requests',
)
external int c_aether_state_store_mcp_app_drain_guest_requests(
  int storePtr,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.IntPtr Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_aot_mcp_app_resolve_guest_reply')
external int c_aether_aot_mcp_app_resolve_guest_reply(
  int enginePtr,
  ffi.Pointer<ffi.Uint8> cbPtr,
  int cbLen,
  ffi.Pointer<ffi.Uint8> replyPtr,
  int replyLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.IntPtr Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_aot_resolve_plugin_result_cursor')
external int c_aether_aot_resolve_plugin_result_cursor(
  int enginePtr,
  ffi.Pointer<ffi.Uint8> cursorPtr,
  int cursorLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<ffi.Void Function(ffi.Int64)>(
  symbol: 'c_aether_aot_mcp_app_invoke_guest_teardown',
)
external void c_aether_aot_mcp_app_invoke_guest_teardown(int enginePtr);

@ffi.Native<ffi.Uint8 Function(ffi.Int64)>(
  symbol: 'c_aether_viewport_agent_tools_has_tools',
  isLeaf: true,
)
external int c_aether_viewport_agent_tools_has_tools(int viewportPtr);

@ffi.Native<
  ffi.Size Function(ffi.Int64, ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)
>(symbol: 'c_aether_viewport_agent_tools_catalog', isLeaf: true)
external int c_aether_viewport_agent_tools_catalog(
  int viewportPtr,
  int storePtr,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_viewport_agent_tool_prepare_invocation')
external int c_aether_viewport_agent_tool_prepare_invocation(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> namePtr,
  int nameLen,
  ffi.Pointer<ffi.Uint8> argsJsonPtr,
  int argsJsonLen,
  int storePtr,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_viewport_agent_tool_evaluate_result', isLeaf: true)
external int c_aether_viewport_agent_tool_evaluate_result(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> namePtr,
  int nameLen,
  ffi.Pointer<ffi.Uint8> eventJsonPtr,
  int eventJsonLen,
  int storePtr,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_viewport_agent_tool_submission', isLeaf: true)
external int c_aether_viewport_agent_tool_submission(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> namePtr,
  int nameLen,
  ffi.Pointer<ffi.Uint8> eventJsonPtr,
  int eventJsonLen,
  int storePtr,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

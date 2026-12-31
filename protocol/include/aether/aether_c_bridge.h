/*
 * Copyright 2026 Google LLC
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

#ifndef AETHER_C_BRIDGE_H_  // NOLINT(build/header_guard)
#define AETHER_C_BRIDGE_H_

#include <stddef.h>
#include <stdint.h>
#include <sys/types.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ========================================================================== */
/* Thread-Local Overflow Result Readers                                       */
/* ========================================================================== */

size_t c_aether_read_result_bytes(uint8_t* out_buf, size_t buf_cap);
size_t c_aether_take_parked_handles(int64_t* out_buf, size_t buf_cap);

/* ========================================================================== */
/* AetherHostState Lifecycle & Layout Application                             */
/* ========================================================================== */

int64_t c_aether_viewport_new(void);
void c_aether_viewport_free(int64_t viewport_ptr);
int64_t c_aether_viewport_snapshot_tree(int64_t viewport_ptr);
void c_aether_viewport_bind_state_store(int64_t viewport_ptr,
                                        int64_t store_ptr);
void c_aether_viewport_bind_layout_cache(int64_t viewport_ptr,
                                         int64_t cache_ptr);
void c_aether_viewport_set_native_asset_scope(int64_t viewport_ptr,
                                              uint64_t scope);
int32_t c_aether_viewport_apply_layout(int64_t viewport_ptr, int64_t store_ptr,
                                       const uint8_t* bytes_ptr,
                                       size_t bytes_len, uint8_t* err_out,
                                       size_t err_cap);
size_t c_aether_viewport_title(int64_t viewport_ptr, uint8_t* out_buf,
                               size_t buf_cap);
size_t c_aether_viewport_script_module(int64_t viewport_ptr, uint8_t* out_buf,
                                       size_t buf_cap);
int32_t c_aether_viewport_apply_color_scheme(int64_t viewport_ptr, uint8_t dark,
                                             int64_t* out_handles,
                                             size_t out_cap);
int32_t c_aether_viewport_apply_contrast(int64_t viewport_ptr, uint8_t high,
                                         int64_t* out_handles, size_t out_cap);
int32_t c_aether_viewport_inherit_text_from(int64_t viewport_ptr,
                                            int64_t parent_viewport_ptr,
                                            int64_t node_handle,
                                            int64_t* out_handles,
                                            size_t out_cap);
int64_t c_aether_viewport_get_theme_variable(int64_t viewport_ptr,
                                             const uint8_t* key_ptr,
                                             size_t key_len, uint8_t* out_buf,
                                             size_t buf_cap);
size_t c_aether_viewport_mcp_app_accept(int64_t viewport_ptr,
                                        const uint8_t* id_ptr, size_t id_len,
                                        uint8_t* out_buf, size_t buf_cap);
size_t c_aether_mcp_app_resolve_request_url_with_accept(
    const uint8_t* base_url_ptr, size_t base_url_len, const uint8_t* uri_ptr,
    size_t uri_len, const uint8_t* server_ptr, size_t server_len,
    const uint8_t* accept_ptr, size_t accept_len, uint8_t* out_buf,
    size_t buf_cap);
size_t c_aether_mcp_app_validate_resolution_with_accept(
    const uint8_t* body_ptr, size_t body_len, int32_t status,
    const uint8_t* base_url_ptr, size_t base_url_len,
    uint8_t from_host_function, const uint8_t* accept_ptr, size_t accept_len,
    uint8_t* out_buf, size_t buf_cap);
uint8_t c_aether_mcp_app_check_connect_url(const uint8_t* url_ptr,
                                           size_t url_len,
                                           const uint8_t* domains_nul_ptr,
                                           size_t domains_nul_len);
void c_aether_viewport_mcp_app_init_guest_store(
    int64_t viewport_ptr, const uint8_t* id_ptr, size_t id_len,
    int64_t parent_store_ptr, int64_t guest_store_ptr, const uint8_t* ns_ptr,
    size_t ns_len, const uint8_t* theme_ptr, size_t theme_len, uint8_t trusted,
    const uint8_t* domains_nul_ptr, size_t domains_nul_len);
uint8_t c_aether_viewport_mcp_app_sync_guest_store(
    int64_t viewport_ptr, const uint8_t* id_ptr, size_t id_len,
    int64_t parent_store_ptr, int64_t guest_store_ptr, const uint8_t* theme_ptr,
    size_t theme_len);

/* ========================================================================== */
/* LayoutCache Lifecycle                                                      */
/* ========================================================================== */

int64_t c_aether_layout_cache_new(void);
int64_t c_aether_layout_cache_retain(int64_t cache_ptr);
void c_aether_layout_cache_free(int64_t cache_ptr);

/* ========================================================================== */
/* StateStore & Generic C-ABI Change Sink                                     */
/* ========================================================================== */

typedef void (*CStateChangeCallback)(void* ctx, const uint8_t* key_ptr,
                                     size_t key_len, const uint8_t* val_ptr,
                                     size_t val_len);
typedef void (*CContextDropCallback)(void* ctx);

int64_t c_aether_state_store_new(void);
int64_t c_aether_state_store_retain(int64_t store_ptr);
void c_aether_state_store_free(int64_t store_ptr);

ssize_t c_aether_state_store_get(int64_t store_ptr, const uint8_t* key_ptr,
                                 size_t key_len, uint8_t* out_buf,
                                 size_t buf_cap);
void c_aether_state_store_set(int64_t store_ptr, const uint8_t* key_ptr,
                              size_t key_len, const uint8_t* val_ptr,
                              size_t val_len);
void c_aether_state_store_append_state_string(int64_t store_ptr,
                                              const uint8_t* key_ptr,
                                              size_t key_len,
                                              const uint8_t* chunk_ptr,
                                              size_t chunk_len);
void c_aether_state_store_remove(int64_t store_ptr, const uint8_t* key_ptr,
                                 size_t key_len);
void c_aether_state_store_begin_batch(int64_t store_ptr);
void c_aether_state_store_commit_batch(int64_t store_ptr);
void c_aether_state_store_set_route_trusted(int64_t store_ptr, uint8_t trusted);
uint8_t c_aether_state_store_is_route_trusted(int64_t store_ptr);
uint8_t c_aether_state_store_emit_host_event(int64_t store_ptr,
                                             const uint8_t* type_ptr,
                                             size_t type_len,
                                             const uint8_t* payload_ptr,
                                             size_t payload_len);
void c_aether_state_store_refuse_host_events(int64_t store_ptr);

ssize_t c_aether_state_store_write_gated(int64_t store_ptr,
                                         const uint8_t* key_ptr, size_t key_len,
                                         const uint8_t* val_ptr, size_t val_len,
                                         int32_t source, uint8_t is_trusted,
                                         uint8_t* out_buf, size_t buf_cap);
ssize_t c_aether_gated_state_key(const uint8_t* key_ptr, size_t key_len,
                                 uint8_t is_trusted, int32_t source,
                                 uint8_t* out_buf, size_t buf_cap);
size_t c_aether_control_read_key(const uint8_t* key_ptr, size_t key_len,
                                 uint8_t is_trusted, uint8_t* out_buf,
                                 size_t buf_cap);
void c_aether_state_store_purge_sandbox(int64_t store_ptr);
size_t c_aether_state_store_reset_route(int64_t store_ptr, uint8_t* out_buf,
                                        size_t buf_cap);
uint8_t c_aether_state_store_apply_server_action_response(
    int64_t store_ptr, const uint8_t* content_type_ptr, size_t content_type_len,
    const uint8_t* body_ptr, size_t body_len, const uint8_t* target_key_ptr,
    size_t target_key_len, const uint8_t* target_binding_ptr,
    size_t target_binding_len, uint8_t is_trusted);
uint8_t c_aether_state_store_apply_push_json(int64_t store_ptr,
                                             const uint8_t* json_ptr,
                                             size_t json_len,
                                             uint8_t is_trusted);
uint8_t c_aether_state_store_apply_push_json_batch(int64_t store_ptr,
                                                   const uint8_t* buf_ptr,
                                                   size_t buf_len,
                                                   uint8_t is_trusted);
ssize_t c_aether_state_store_get_json(int64_t store_ptr, const uint8_t* key_ptr,
                                      size_t key_len, uint8_t* out_buf,
                                      size_t buf_cap);
uint8_t c_aether_state_store_set_json(int64_t store_ptr, const uint8_t* key_ptr,
                                      size_t key_len, const uint8_t* json_ptr,
                                      size_t json_len);
uint8_t c_aether_state_store_apply_delta_bytes(int64_t store_ptr,
                                               const uint8_t* bytes_ptr,
                                               size_t bytes_len, int32_t source,
                                               uint8_t is_trusted);
void c_aether_state_store_register_resource(
    int64_t store_ptr, const uint8_t* id_ptr, size_t id_len,
    const uint8_t* append_key_ptr, size_t append_key_len,
    const uint8_t* cursor_key_ptr, size_t cursor_key_len);
int32_t c_aether_state_store_apply_resource_response(
    int64_t store_ptr, const uint8_t* id_ptr, size_t id_len,
    const uint8_t* content_type_ptr, size_t content_type_len,
    const uint8_t* body_ptr, size_t body_len, uint8_t is_trusted);
uint64_t c_aether_state_store_add_listener(int64_t store_ptr, void* ctx,
                                           CStateChangeCallback on_change,
                                           CContextDropCallback on_drop);
void c_aether_state_store_remove_listener(int64_t store_ptr, uint64_t token);
uint8_t c_aether_state_store_mcp_app_is_connect_allowed(int64_t store_ptr,
                                                        const uint8_t* url_ptr,
                                                        size_t url_len);
size_t c_aether_state_store_mcp_app_drain_guest_requests(int64_t store_ptr,
                                                         uint8_t* out_buf,
                                                         size_t buf_cap);

/* ========================================================================== */
/* AotEngine & Router                                                         */
/* ========================================================================== */

int64_t c_aether_aot_engine_new(int64_t store_ptr, int64_t cache_ptr);
int64_t c_aether_aot_engine_retain(int64_t engine_ptr);
void c_aether_aot_engine_free(int64_t engine_ptr);
void c_aether_aot_update_environment(
    int64_t engine_ptr, const uint8_t* scheme_ptr, size_t scheme_len,
    double font_scale, double viewport_width, double viewport_height,
    const uint8_t* platform_ptr, size_t platform_len);
size_t c_aether_aot_evaluate_ast(int64_t engine_ptr, const uint8_t* ast_ptr,
                                 size_t ast_len, const uint8_t* scope_ptr,
                                 size_t scope_len, uint8_t* out_buf,
                                 size_t buf_cap);
size_t c_aether_aot_evaluate_state_writes(int64_t engine_ptr,
                                          const uint8_t* ast_ptr,
                                          size_t ast_len,
                                          const uint8_t* scope_ptr,
                                          size_t scope_len, uint8_t* out_buf,
                                          size_t buf_cap);
size_t c_aether_aot_resolve_commands_ref(int64_t engine_ptr,
                                         const uint8_t* ast_ptr, size_t ast_len,
                                         const uint8_t* scope_ptr,
                                         size_t scope_len, uint8_t* out_buf,
                                         size_t buf_cap);
size_t c_aether_aot_row_scope_with_binding(
    int64_t engine_ptr, const uint8_t* scope_ptr, size_t scope_len,
    const uint8_t* name_ptr, size_t name_len, const uint8_t* ast_ptr,
    size_t ast_len, uint8_t* out_buf, size_t buf_cap);
size_t c_aether_aot_row_scopes_for_each(
    int64_t engine_ptr, const uint8_t* scope_ptr, size_t scope_len,
    const uint8_t* list_ast_ptr, size_t list_ast_len, const uint8_t* item_ptr,
    size_t item_len, const uint8_t* index_ptr, size_t index_len,
    uint8_t* out_buf, size_t buf_cap);
void c_aether_aot_run_state_derivation(int64_t engine_ptr,
                                       int64_t viewport_ptr);
ssize_t c_aether_aot_run_state_derivation_in_namespace(
    int64_t engine_ptr, int64_t viewport_ptr, const uint8_t* ns_ptr,
    size_t ns_len, uint8_t* out_buf, size_t buf_cap);
ssize_t c_aether_aot_evaluate_script_sandboxed(
    int64_t engine_ptr, const uint8_t* script_ptr, size_t script_len,
    const uint8_t* ns_ptr, size_t ns_len, uint8_t is_trusted,
    const uint8_t* rpc_nul_ptr, size_t rpc_nul_len, const uint8_t* scope_ptr,
    size_t scope_len, uint8_t* out_buf, size_t buf_cap);
ssize_t c_aether_aot_mcp_app_resolve_guest_reply(
    int64_t engine_ptr, const uint8_t* cb_ptr, size_t cb_len,
    const uint8_t* reply_ptr, size_t reply_len, uint8_t* out_buf,
    size_t buf_cap);
ssize_t c_aether_aot_resolve_plugin_result_cursor(
    int64_t engine_ptr, const uint8_t* cursor_ptr, size_t cursor_len,
    uint8_t* out_buf, size_t buf_cap);
void c_aether_aot_mcp_app_invoke_guest_teardown(int64_t engine_ptr);

int64_t c_aether_aot_get_router(int64_t engine_ptr);
int64_t c_aether_router_retain(int64_t router_ptr);
void c_aether_router_free(int64_t router_ptr);
void c_aether_router_register_route(int64_t router_ptr, const uint8_t* path_ptr,
                                    size_t path_len, const uint8_t* bytes_ptr,
                                    size_t bytes_len);
void c_aether_router_seed_root(int64_t router_ptr, const uint8_t* path_ptr,
                               size_t path_len);
uint8_t c_aether_router_navigate(int64_t router_ptr, const uint8_t* path_ptr,
                                 size_t path_len, const uint8_t* params_nul_ptr,
                                 size_t params_nul_len, int32_t transition,
                                 uint8_t replace);
uint8_t c_aether_router_pop(int64_t router_ptr);
uint8_t c_aether_router_reload(int64_t router_ptr);
size_t c_aether_router_poll_commands(int64_t router_ptr, uint8_t* out_buf,
                                     size_t buf_cap);

/* ========================================================================== */
/* Native Assets, Tokens, Proto-to-Cursor & Formatting Helpers                */
/* ========================================================================== */

void c_aether_set_native_platform(const uint8_t* platform_ptr,
                                  size_t platform_len);
uint8_t c_aether_load_native_seed(const uint8_t* bytes_ptr, size_t bytes_len);
uint8_t c_aether_load_style_table_bytes(const uint8_t* bytes_ptr,
                                        size_t bytes_len);
uint8_t c_aether_load_tokens_bytes(const uint8_t* bytes_ptr, size_t bytes_len);
uint8_t c_aether_ingest_fetched_native_asset(
    uint64_t scope, const uint8_t* kind_ptr, size_t kind_len,
    const uint8_t* hash_ptr, size_t hash_len, const uint8_t* bytes_ptr,
    size_t bytes_len);
size_t c_aether_native_asset_headers(uint8_t* out_buf, size_t buf_cap);
size_t c_aether_native_assets_to_fetch(const uint8_t* layout_ptr,
                                       size_t layout_len, uint8_t* out_buf,
                                       size_t buf_cap);
// The URL path of `route`'s `.pb` page under `base_path`
// (`aether_common::route_url`), as UTF-8 bytes.
size_t c_aether_route_url(const uint8_t* route_ptr, size_t route_len,
                          const uint8_t* base_ptr, size_t base_len,
                          uint8_t* out_buf, size_t buf_cap);
// A `LayoutResponse`'s normalized `base_path` (`sys.base_path`), as UTF-8
// bytes; 0 bytes when it has none.
size_t c_aether_layout_base_path(const uint8_t* layout_ptr, size_t layout_len,
                                 uint8_t* out_buf, size_t buf_cap);
uint64_t c_aether_token_generation(void);
int64_t c_aether_resolve_color_for_theme(const uint8_t* key_ptr, size_t key_len,
                                         uint8_t dark, uint8_t high_contrast);
double c_aether_resolve_dimension_dp(const uint8_t* key_ptr, size_t key_len);
int32_t c_aether_resolve_material_token_key(const uint8_t* key_ptr,
                                            size_t key_len);
size_t c_aether_resolve_string_token_key(const uint8_t* key_ptr, size_t key_len,
                                         uint8_t* out_buf, size_t buf_cap);
size_t c_aether_resolve_material_icon(const uint8_t* name_ptr, size_t name_len,
                                      uint8_t* out_buf, size_t buf_cap);
int32_t c_aether_icon_flags(const uint8_t* name_ptr, size_t name_len);
uint8_t c_aether_load_icon_bundle_bytes(const uint8_t* bytes_ptr,
                                        size_t bytes_len);
void c_aether_clear_icon_bundle(void);
uint64_t c_aether_icon_bundle_generation(void);
size_t c_aether_icon_glyph(const uint8_t* name_ptr, size_t name_len,
                           int32_t fill, int32_t weight, int32_t platform,
                           uint8_t* out_buf, size_t buf_cap);
ssize_t c_aether_proto_to_cursor(int32_t kind, const uint8_t* bytes_ptr,
                                 size_t bytes_len, uint8_t* out_buf,
                                 size_t buf_cap);
ssize_t c_aether_expr_reads(const uint8_t* ast_ptr, size_t ast_len,
                            uint8_t* out_buf, size_t buf_cap);
size_t c_aether_js_number_to_string(double value, uint8_t* out_buf,
                                    size_t buf_cap);
ssize_t c_aether_prepare_server_action_request(
    int32_t transport, int32_t enc_type, const uint8_t* action_ptr,
    size_t action_len, const uint8_t* rollback_ptr, size_t rollback_len,
    const uint8_t* params_nul_ptr, size_t params_nul_len, uint8_t* out_buf,
    size_t buf_cap);
ssize_t c_aether_patch_host_payload(const uint8_t* type_ptr, size_t type_len,
                                    const uint8_t* payload_ptr,
                                    size_t payload_len,
                                    const uint8_t* args_nul_ptr,
                                    size_t args_nul_len, uint8_t* out_buf,
                                    size_t buf_cap);
uint8_t c_aether_load_proto_schema_table_bytes(const uint8_t* bytes_ptr,
                                               size_t bytes_len);

/* ========================================================================== */
/* CSS Flexbox / Overlay Layout Solver C-ABI                                  */
/* ========================================================================== */

typedef struct CLayoutWireInput {
  int32_t run_mode;
  float known_w;
  float known_h;
  int32_t avail_w_kind;
  float avail_w;
  int32_t avail_h_kind;
  float avail_h;
  float parent_w;
  float parent_h;
  float min_w;
  float min_h;
  int32_t sizing_mode;
} CLayoutWireInput;

typedef int32_t (*CLayoutMeasureCallback)(void* ctx, int32_t child_index,
                                          const CLayoutWireInput* input,
                                          float* out_w, float* out_h);
typedef int32_t (*CLayoutBaselineCallback)(void* ctx, int32_t child_index,
                                           float width, float height,
                                           float* out_baseline);

int32_t c_aether_layout_children(int64_t viewport_ptr, int64_t handle,
                                 int64_t* out_pairs, size_t out_cap_i64s);
int32_t c_aether_layout_insets(int64_t viewport_ptr, int64_t handle,
                               float cb_width, float* out_4_f32s);
void c_aether_layout_mark_dirty(int64_t viewport_ptr, int64_t handle);
int32_t c_aether_layout_solve(int64_t viewport_ptr, int64_t handle,
                              const CLayoutWireInput* input, void* ctx,
                              CLayoutMeasureCallback measure_cb,
                              CLayoutBaselineCallback baseline_cb,
                              float* out_floats, size_t out_len);

/* ========================================================================== */
/* Package Script Modules C-ABI (core/src/c_script_modules.rs)                */
/* Byte formats: core/src/script_module_wire.rs.                              */
/* ========================================================================== */

int32_t c_aether_script_module_register(
    const uint8_t* name_ptr, size_t name_len, const uint8_t* sources_ptr,
    size_t sources_len, const uint8_t* limits_ptr, size_t limits_len,
    const uint8_t* extensions_ptr, size_t extensions_len, uint8_t* err_out,
    size_t err_cap);
void c_aether_script_module_unregister(const uint8_t* name_ptr,
                                       size_t name_len);
size_t c_aether_script_module_call(const uint8_t* name_ptr, size_t name_len,
                                   const uint8_t* path_ptr, size_t path_len,
                                   const uint8_t* args_ptr, size_t args_len,
                                   uint8_t* out_buf, size_t buf_cap);
int32_t c_aether_script_register_kernel_table(const uint8_t* extension_ptr,
                                              size_t extension_len,
                                              const void* table, size_t count,
                                              uint32_t abi_version,
                                              const void* free_fn,
                                              uint8_t* err_out, size_t err_cap);
size_t c_aether_script_index_source_paths(const uint8_t* index_ptr,
                                          size_t index_len, uint8_t* out_buf,
                                          size_t buf_cap);
int32_t c_aether_script_register_index(const uint8_t* index_ptr,
                                       size_t index_len,
                                       const uint8_t* contents_ptr,
                                       size_t contents_len, uint8_t* err_out,
                                       size_t err_cap);

#ifdef __cplusplus
}
#endif

#endif  // AETHER_C_BRIDGE_H_  // NOLINT(build/header_guard)

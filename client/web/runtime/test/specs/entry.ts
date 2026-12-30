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

// esbuild entry for the runtime specs: every *_spec.ts is imported here so
// one bundle carries the whole suite (see tools/testing/run_web_specs.py).

import './aria_state_spec';
import './attr_spec_spec';
import './attributed_spec';
import './auth_spec';
import './blobs_spec';
import './booted_page_spec';
import './bound_color_spec';
import './canvas2d_spec';
import './class_spec_spec';
import './collapsing_header_spec';
import './range_slider_spec';
import './dialog_spec';
import './file_picker_spec';
import './gesture_physics_spec';
import './golden_contract_spec';
import './grpc_spec';
import './html_image_long_press_spec';
import './keyed_row_reuse_spec';
import './lazy_view_loading_spec';
import './lazy_view_reactive_spec';
import './lifecycle_spec';
import './lottie_view_spec';
import './mcp_app_host_spec';
import './media_session_spec';
import './notifications_spec';
import './offline_queue_spec';
import './pinch_end_spec';
import './playback_spec';
import './qr_decoder_spec';
import './route_document_spec';
import './route_policy_spec';
import './route_trust_spec';
import './route_url_spec';
import './router_location_spec';
import './secure_storage_spec';
import './sandbox_spec';
import './sse_explicit_spec';
import './scroll_container_spec';
import './scroll_link_spec';
import './sep1865_guest_spec';
import './share_files_spec';
import './spring_spec';
import './state_semantics_spec';
import './studio_dev_pill_spec';
import './studio_editor_spec';
import './studio_host_bridge_spec';
import './suspense_spec';
import './sw_offline_spec';
import './text_fit_spec';
import './three_live_view_spec';
import './trusted_types_spec';
import './url_policy_spec';
import './virtual_scroll_spec';
import './webmcp_spec';
import './windowed_range_spec';

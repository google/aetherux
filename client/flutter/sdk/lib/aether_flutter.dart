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

/// Open-source Flutter client runtime for AetherUX.
library;

export 'aether_flutter_core.dart';
export 'aether_web.dart';
export 'src/layout/flex_layout.dart';
export 'src/mcp/agent_tool_bridge.dart';
export 'src/mcp/mcp_app_host.dart';
export 'src/native_views/native_view_registry.dart';
export 'src/network/layout_stream.dart';
export 'src/security/untrusted_dialog.dart';
export 'src/state/state_bridge.dart';
export 'src/widgets/action_dispatcher.dart';
export 'src/widgets/aether_host.dart';
export 'src/widgets/auth_offline_telemetry.dart';
export 'src/widgets/blob_registry.dart';
export 'src/widgets/cached_image.dart';
export 'src/widgets/collapsing_header.dart'
    show
        CollapsingHeaderMath,
        FractionHeight,
        FractionRequest,
        FractionScrollTo;
export 'src/widgets/fonts.dart';
export 'src/widgets/form_components.dart';
export 'src/widgets/gesture_physics.dart';
export 'src/widgets/html_renderer.dart';
export 'src/widgets/lazy_view.dart';
export 'src/widgets/lazy_view_loading.dart';
export 'src/widgets/media_playback.dart';
export 'src/widgets/node_accessibility.dart';
export 'src/widgets/node_gestures.dart';
export 'src/widgets/node_renderer.dart';
export 'src/widgets/node_style.dart';
export 'src/widgets/range_slider_math.dart' show RangeSliderMath;
export 'src/widgets/runtime_controller.dart';
export 'src/widgets/scroll_primitives.dart';
export 'src/widgets/sheet_detents.dart'
    show
        SheetDetentFitContent,
        SheetDetentFraction,
        SheetDetentHeightDp,
        SheetDetentMath,
        SheetDetentSpec;
export 'src/widgets/transitions.dart';
export 'src/widgets/visibility.dart';

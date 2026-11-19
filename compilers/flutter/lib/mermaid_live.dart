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

/// Mermaid diagram view (`package:aether_flutter/mermaid_live.dart`).
library aether_mermaid_live;

import 'widgets.dart';

class MermaidNodeClickEvent {
  final String id;
  final String kind;
  final String label;
  final String callback;
  final String tooltip;

  const MermaidNodeClickEvent({
    this.id = '',
    this.kind = '',
    this.label = '',
    this.callback = '',
    this.tooltip = '',
  });
}

class MermaidRenderEvent {
  final double width;
  final double height;

  const MermaidRenderEvent({this.width = 0, this.height = 0});
}

class MermaidErrorEvent {
  final String code;
  final int line;
  final String message;
  final String suggestedFix;

  const MermaidErrorEvent({
    this.code = '',
    this.line = 1,
    this.message = '',
    this.suggestedFix = '',
  });
}

class MermaidLive extends Widget {
  final String? code;
  final String? src;
  final String theme;
  final bool editable;
  final bool streaming;
  final bool panZoom;
  final bool showSource;
  final bool rtl;
  final void Function(MermaidNodeClickEvent)? onNodeClick;
  final void Function(MermaidRenderEvent)? onRender;
  final void Function(MermaidErrorEvent)? onError;
  final Widget? fallback;

  const MermaidLive({
    super.key,
    this.code,
    this.src,
    this.theme = 'auto',
    this.editable = false,
    this.streaming = false,
    this.panZoom = false,
    this.showSource = false,
    this.rtl = false,
    this.onNodeClick,
    this.onRender,
    this.onError,
    this.fallback,
  });
}

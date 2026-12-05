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

/// D3 v7 data visualization view (`package:aether_flutter/d3_live.dart`).
library aether_d3_live;

import 'widgets.dart';

class D3MarkTapEvent {
  final String id;
  final String kind;
  final String label;
  final String tooltip;
  final String datum;
  final String from;
  final String to;

  const D3MarkTapEvent({
    this.id = '',
    this.kind = '',
    this.label = '',
    this.tooltip = '',
    this.datum = '',
    this.from = '',
    this.to = '',
  });
}

class D3MarkHoverEvent {
  final String id;
  final String kind;
  final String label;
  final String tooltip;
  final String from;
  final String to;

  const D3MarkHoverEvent({
    this.id = '',
    this.kind = '',
    this.label = '',
    this.tooltip = '',
    this.from = '',
    this.to = '',
  });
}

class D3SelectEvent {
  final String ids;
  final String primaryId;
  final String source;

  const D3SelectEvent({this.ids = '', this.primaryId = '', this.source = ''});
}

class D3ZoomEvent {
  final double k;
  final double x;
  final double y;

  const D3ZoomEvent({this.k = 1, this.x = 0, this.y = 0});
}

class D3BrushEvent {
  final String selection;

  const D3BrushEvent({this.selection = ''});
}

class D3EmitEvent {
  final String name;
  final String payload;

  const D3EmitEvent({this.name = '', this.payload = ''});
}

class D3ErrorEvent {
  final String code;
  final String message;
  final String hint;

  const D3ErrorEvent({this.code = '', this.message = '', this.hint = ''});
}

class D3Live extends Widget {
  final String? code;
  final String? src;
  final Object? data;
  final Object? state;
  final double width;
  final double height;
  final String theme;
  final String sandbox;
  final Object? selectedMarks;
  final bool selectable;
  final bool multiSelect;
  final bool panZoom;
  final bool streaming;
  final void Function(D3MarkTapEvent)? onMarkTap;
  final void Function(D3MarkTapEvent)? onEdgeTap;
  final void Function(D3MarkHoverEvent)? onMarkHover;
  final void Function(D3SelectEvent)? onSelect;
  final void Function(D3ZoomEvent)? onZoom;
  final void Function(D3BrushEvent)? onBrush;
  final void Function(D3EmitEvent)? onEmit;
  final void Function(D3ErrorEvent)? onError;
  final Widget? fallback;

  const D3Live({
    super.key,
    this.code,
    this.src,
    this.data,
    this.state,
    this.width = 640,
    this.height = 400,
    this.theme = 'auto',
    this.sandbox = 'auto',
    this.selectedMarks,
    this.selectable = false,
    this.multiSelect = false,
    this.panZoom = false,
    this.streaming = false,
    this.onMarkTap,
    this.onEdgeTap,
    this.onMarkHover,
    this.onSelect,
    this.onZoom,
    this.onBrush,
    this.onEmit,
    this.onError,
    this.fallback,
  });
}

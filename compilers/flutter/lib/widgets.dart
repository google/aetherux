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

/// Core Flutter widget stubs (`Widget`, `StatelessWidget`, `StatefulWidget`,
/// `State<T>`, `BuildContext`, layout, rich text, custom paint, and gesture
/// primitives).
library aether_flutter_widgets;

import 'aether_annotations.dart';
import 'painting.dart';

export 'aether_annotations.dart';

class Key {
  final String value;
  const Key(this.value);
}

class ValueKey<T> extends Key {
  final T typedValue;
  const ValueKey(this.typedValue) : super('$typedValue');
}

class UniqueKey extends Key {
  UniqueKey() : super('unique');
}

class BuildContext {
  const BuildContext();
}

abstract class Widget {
  final Key? key;
  const Widget({this.key});
}

abstract class StatelessWidget extends Widget {
  const StatelessWidget({super.key});
  Widget build(BuildContext context);
}

abstract class StatefulWidget extends Widget {
  const StatefulWidget({super.key});
  State createState();
}

abstract class State<T extends StatefulWidget> {
  T get widget => throw UnimplementedError();
  BuildContext get context => const BuildContext();
  void setState(void Function() fn) => fn();
  void initState() {}
  void dispose() {}
  Widget build(BuildContext context);
}

enum MainAxisAlignment {
  start,
  end,
  center,
  spaceBetween,
  spaceAround,
  spaceEvenly,
}

enum MainAxisSize { min, max }

enum CrossAxisAlignment { start, end, center, stretch, baseline }

enum WrapAlignment {
  start,
  end,
  center,
  spaceBetween,
  spaceAround,
  spaceEvenly,
}

enum WrapCrossAlignment { start, end, center }

enum Axis { horizontal, vertical }

enum Clip { none, hardEdge, antiAlias, antiAliasWithSaveLayer }

enum BoxFit { fill, contain, cover, fitWidth, fitHeight, none, scaleDown }

enum HitTestBehavior { deferToChild, opaque, translucent }

class BoxConstraints {
  final double minWidth;
  final double maxWidth;
  final double minHeight;
  final double maxHeight;

  const BoxConstraints({
    this.minWidth = 0.0,
    this.maxWidth = double.infinity,
    this.minHeight = 0.0,
    this.maxHeight = double.infinity,
  });

  const BoxConstraints.expand({double? width, double? height})
    : minWidth = width ?? double.infinity,
      maxWidth = width ?? double.infinity,
      minHeight = height ?? double.infinity,
      maxHeight = height ?? double.infinity;
}

class Container extends Widget {
  final Alignment? alignment;
  final EdgeInsets? padding;
  final EdgeInsets? margin;
  final Color? color;
  final BoxDecoration? decoration;
  final double? width;
  final double? height;
  final BoxConstraints? constraints;
  final Clip clipBehavior;
  final Widget? child;

  const Container({
    super.key,
    this.alignment,
    this.padding,
    this.margin,
    this.color,
    this.decoration,
    this.width,
    this.height,
    this.constraints,
    this.clipBehavior = Clip.none,
    this.child,
  });
}

class Padding extends Widget {
  final EdgeInsets padding;
  final Widget? child;
  const Padding({super.key, required this.padding, this.child});
}

class SizedBox extends Widget {
  final double? width;
  final double? height;
  final Widget? child;
  const SizedBox({super.key, this.width, this.height, this.child});
  const SizedBox.shrink({super.key}) : width = 0.0, height = 0.0, child = null;
  const SizedBox.expand({super.key, this.child})
    : width = double.infinity,
      height = double.infinity;
  const SizedBox.square({super.key, double? dimension, this.child})
    : width = dimension,
      height = dimension;
}

class Expanded extends Widget {
  final int flex;
  final Widget child;
  const Expanded({super.key, this.flex = 1, required this.child});
}

class Flexible extends Widget {
  final int flex;
  final Widget child;
  const Flexible({super.key, this.flex = 1, required this.child});
}

class Spacer extends Widget {
  final int flex;
  const Spacer({super.key, this.flex = 1});
}

class Align extends Widget {
  final Alignment alignment;
  final Widget? child;
  const Align({super.key, this.alignment = Alignment.center, this.child});
}

class Center extends Widget {
  final Widget? child;
  const Center({super.key, this.child});
}

class Opacity extends Widget {
  final double opacity;
  final Widget? child;
  const Opacity({super.key, required this.opacity, this.child});
}

class ClipRRect extends Widget {
  final BorderRadius borderRadius;
  final Clip clipBehavior;
  final Widget? child;
  const ClipRRect({
    super.key,
    this.borderRadius = BorderRadius.zero,
    this.clipBehavior = Clip.antiAlias,
    this.child,
  });
}

class ClipOval extends Widget {
  final Clip clipBehavior;
  final Widget? child;
  const ClipOval({super.key, this.clipBehavior = Clip.antiAlias, this.child});
}

class ClipRect extends Widget {
  final Object? clipper;
  final Clip clipBehavior;
  final Widget? child;
  const ClipRect({
    super.key,
    this.clipper,
    this.clipBehavior = Clip.hardEdge,
    this.child,
  });
}

class AnimatedRotation extends Widget {
  final double turns;
  final Duration duration;
  final Curve curve;
  final Alignment alignment;
  final Widget? child;
  const AnimatedRotation({
    super.key,
    required this.turns,
    required this.duration,
    this.curve = Curves.linear,
    this.alignment = Alignment.center,
    this.child,
  });
}

class DecoratedBox extends Widget {
  final BoxDecoration decoration;
  final Widget? child;
  const DecoratedBox({super.key, required this.decoration, this.child});
}

class ColoredBox extends Widget {
  final Color color;
  final Widget? child;
  const ColoredBox({super.key, required this.color, this.child});
}

class AspectRatio extends Widget {
  final double aspectRatio;
  final Widget? child;
  const AspectRatio({super.key, required this.aspectRatio, this.child});
}

class ConstrainedBox extends Widget {
  final BoxConstraints constraints;
  final Widget? child;
  const ConstrainedBox({super.key, required this.constraints, this.child});
}

class Row extends Widget {
  final MainAxisAlignment mainAxisAlignment;
  final MainAxisSize mainAxisSize;
  final CrossAxisAlignment crossAxisAlignment;
  final TextDirection? textDirection;
  final VerticalDirection verticalDirection;
  final TextBaseline? textBaseline;
  final double spacing;
  final Widget? child;
  final List<Widget> children;

  const Row({
    super.key,
    this.mainAxisAlignment = MainAxisAlignment.start,
    this.mainAxisSize = MainAxisSize.max,
    this.crossAxisAlignment = CrossAxisAlignment.center,
    this.textDirection,
    this.verticalDirection = VerticalDirection.down,
    this.textBaseline,
    this.spacing = 0.0,
    this.child,
    this.children = const <Widget>[],
  });
}

class Column extends Widget {
  final MainAxisAlignment mainAxisAlignment;
  final MainAxisSize mainAxisSize;
  final CrossAxisAlignment crossAxisAlignment;
  final TextDirection? textDirection;
  final VerticalDirection verticalDirection;
  final TextBaseline? textBaseline;
  final double spacing;
  final Widget? child;
  final List<Widget> children;

  const Column({
    super.key,
    this.mainAxisAlignment = MainAxisAlignment.start,
    this.mainAxisSize = MainAxisSize.max,
    this.crossAxisAlignment = CrossAxisAlignment.center,
    this.textDirection,
    this.verticalDirection = VerticalDirection.down,
    this.textBaseline,
    this.spacing = 0.0,
    this.child,
    this.children = const <Widget>[],
  });
}

class Wrap extends Widget {
  final Axis direction;
  final WrapAlignment alignment;
  final WrapCrossAlignment crossAxisAlignment;
  final TextDirection? textDirection;
  final VerticalDirection verticalDirection;
  final Clip clipBehavior;
  final double spacing;
  final double runSpacing;
  final Widget? child;
  final List<Widget> children;

  const Wrap({
    super.key,
    this.direction = Axis.horizontal,
    this.alignment = WrapAlignment.start,
    this.crossAxisAlignment = WrapCrossAlignment.start,
    this.textDirection,
    this.verticalDirection = VerticalDirection.down,
    this.clipBehavior = Clip.none,
    this.spacing = 0.0,
    this.runSpacing = 0.0,
    this.child,
    this.children = const <Widget>[],
  });
}

class SafeArea extends Widget {
  final bool left;
  final bool top;
  final bool right;
  final bool bottom;
  final EdgeInsets minimum;
  final bool maintainBottomViewPadding;
  final Widget child;

  const SafeArea({
    super.key,
    this.left = true,
    this.top = true,
    this.right = true,
    this.bottom = true,
    this.minimum = EdgeInsets.zero,
    this.maintainBottomViewPadding = false,
    required this.child,
  });
}

class FittedBox extends Widget {
  final BoxFit fit;
  final Alignment alignment;
  final Clip clipBehavior;
  final Widget? child;

  const FittedBox({
    super.key,
    this.fit = BoxFit.contain,
    this.alignment = Alignment.center,
    this.clipBehavior = Clip.none,
    this.child,
  });
}

class IgnorePointer extends Widget {
  final bool ignoring;
  final Widget? child;

  const IgnorePointer({super.key, this.ignoring = true, this.child});
}

class AbsorbPointer extends Widget {
  final bool absorbing;
  final Widget? child;

  const AbsorbPointer({super.key, this.absorbing = true, this.child});
}

enum StackFit { loose, expand, passthrough }

class Stack extends Widget {
  final Alignment alignment;
  final StackFit fit;
  final Clip clipBehavior;
  final Widget? child;
  final List<Widget> children;

  const Stack({
    super.key,
    this.alignment = Alignment.topLeft,
    this.fit = StackFit.loose,
    this.clipBehavior = Clip.hardEdge,
    this.child,
    this.children = const <Widget>[],
  });
}

class Positioned extends Widget {
  final double? left;
  final double? top;
  final double? right;
  final double? bottom;
  final double? width;
  final double? height;
  final Widget child;

  const Positioned({
    super.key,
    this.left,
    this.top,
    this.right,
    this.bottom,
    this.width,
    this.height,
    required this.child,
  });

  const Positioned.fill({
    super.key,
    this.left = 0.0,
    this.top = 0.0,
    this.right = 0.0,
    this.bottom = 0.0,
    required this.child,
  }) : width = null,
       height = null;
}

class SingleChildScrollView extends Widget {
  final Axis scrollDirection;
  final bool reverse;
  final EdgeInsets? padding;
  final bool? primary;
  final ScrollPhysics? physics;
  final ScrollController? controller;
  final Clip clipBehavior;
  final Widget? child;

  const SingleChildScrollView({
    super.key,
    this.scrollDirection = Axis.vertical,
    this.reverse = false,
    this.padding,
    this.primary,
    this.physics,
    this.controller,
    this.clipBehavior = Clip.hardEdge,
    this.child,
  });
}

abstract class InlineSpan {
  const InlineSpan();
}

class TextSpan extends InlineSpan {
  final String? text;
  final List<InlineSpan>? children;
  final TextStyle? style;

  const TextSpan({this.text, this.children, this.style});
}

enum PlaceholderAlignment {
  baseline,
  aboveBaseline,
  belowBaseline,
  top,
  bottom,
  middle,
}

class WidgetSpan extends InlineSpan {
  final Widget child;
  final PlaceholderAlignment alignment;
  const WidgetSpan({
    required this.child,
    this.alignment = PlaceholderAlignment.bottom,
  });
}

class Text extends Widget {
  final String? data;
  final InlineSpan? textSpan;
  final TextStyle? style;
  final TextAlign? textAlign;
  final TextOverflow? overflow;
  final int? maxLines;
  final bool? softWrap;
  final String? semanticsLabel;
  final TextDirection? textDirection;
  final Locale? locale;

  const Text(
    String this.data, {
    super.key,
    this.style,
    this.textAlign,
    this.overflow,
    this.maxLines,
    this.softWrap,
    this.semanticsLabel,
    this.textDirection,
    this.locale,
  }) : textSpan = null;

  const Text.rich(
    InlineSpan this.textSpan, {
    super.key,
    this.style,
    this.textAlign,
    this.overflow,
    this.maxLines,
    this.softWrap,
    this.semanticsLabel,
    this.textDirection,
    this.locale,
  }) : data = null;
}

class Directionality extends Widget {
  final TextDirection textDirection;
  final Widget child;
  const Directionality({
    super.key,
    required this.textDirection,
    required this.child,
  });
  static TextDirection of(BuildContext context) => TextDirection.ltr;
}

class Transform extends Widget {
  final Offset? offset;
  final double? scale;
  final double? angle;
  final bool flipX;
  final bool flipY;
  final Widget? child;

  const Transform({super.key, this.offset, this.scale, this.angle, this.child})
    : flipX = false,
      flipY = false;

  const Transform.translate({
    super.key,
    required Offset this.offset,
    this.child,
  }) : scale = null,
       angle = null,
       flipX = false,
       flipY = false;

  const Transform.scale({super.key, required double this.scale, this.child})
    : offset = null,
      angle = null,
      flipX = false,
      flipY = false;

  const Transform.rotate({super.key, required double this.angle, this.child})
    : offset = null,
      scale = null,
      flipX = false,
      flipY = false;

  const Transform.flip({
    super.key,
    this.flipX = false,
    this.flipY = false,
    this.child,
  }) : offset = null,
       scale = null,
       angle = null;
}

class RichText extends Widget {
  final InlineSpan text;
  final TextAlign textAlign;
  final TextOverflow overflow;
  final int? maxLines;

  const RichText({
    super.key,
    required this.text,
    this.textAlign = TextAlign.start,
    this.overflow = TextOverflow.clip,
    this.maxLines,
  });
}

class CustomPaint extends Widget {
  final CustomPainter? painter;
  final CustomPainter? foregroundPainter;
  final Size size;
  final Widget? child;

  const CustomPaint({
    super.key,
    this.painter,
    this.foregroundPainter,
    this.size = Size.zero,
    this.child,
  });
}

class TapDownDetails {
  final Offset globalPosition;
  final Offset localPosition;
  const TapDownDetails({
    this.globalPosition = Offset.zero,
    this.localPosition = Offset.zero,
  });
}

class DragDownDetails {
  final Offset globalPosition;
  final Offset localPosition;
  const DragDownDetails({
    this.globalPosition = Offset.zero,
    this.localPosition = Offset.zero,
  });
}

class DragStartDetails {
  final Offset globalPosition;
  final Offset localPosition;
  const DragStartDetails({
    this.globalPosition = Offset.zero,
    this.localPosition = Offset.zero,
  });
}

class DragUpdateDetails {
  final Offset globalPosition;
  final Offset localPosition;
  final Offset delta;
  final double? primaryDelta;
  const DragUpdateDetails({
    this.globalPosition = Offset.zero,
    this.localPosition = Offset.zero,
    this.delta = Offset.zero,
    this.primaryDelta,
  });
}

class DragEndDetails {
  const DragEndDetails();
}

class ScaleStartDetails {
  final Offset focalPoint;
  final Offset localFocalPoint;
  final int pointerCount;
  const ScaleStartDetails({
    this.focalPoint = Offset.zero,
    this.localFocalPoint = Offset.zero,
    this.pointerCount = 0,
  });
}

class ScaleUpdateDetails {
  final Offset focalPoint;
  final Offset localFocalPoint;
  final Offset focalPointDelta;
  final double scale;
  final double horizontalScale;
  final double verticalScale;
  final double rotation;
  final int pointerCount;
  const ScaleUpdateDetails({
    this.focalPoint = Offset.zero,
    this.localFocalPoint = Offset.zero,
    this.focalPointDelta = Offset.zero,
    this.scale = 1.0,
    this.horizontalScale = 1.0,
    this.verticalScale = 1.0,
    this.rotation = 0.0,
    this.pointerCount = 0,
  });
}

class ScaleEndDetails {
  final int pointerCount;
  const ScaleEndDetails({this.pointerCount = 0});
}

class GestureDetector extends Widget {
  final void Function()? onTap;
  final void Function(TapDownDetails)? onTapDown;
  final void Function()? onDoubleTap;
  final void Function()? onLongPress;
  final void Function(DragDownDetails)? onHorizontalDragDown;
  final void Function(DragStartDetails)? onHorizontalDragStart;
  final void Function(DragUpdateDetails)? onHorizontalDragUpdate;
  final void Function(DragEndDetails)? onHorizontalDragEnd;
  final void Function(DragDownDetails)? onVerticalDragDown;
  final void Function(DragUpdateDetails)? onVerticalDragUpdate;
  final void Function(DragDownDetails)? onPanDown;
  final void Function(DragStartDetails)? onPanStart;
  final void Function(DragUpdateDetails)? onPanUpdate;
  final void Function(DragEndDetails)? onPanEnd;
  final void Function(ScaleStartDetails)? onScaleStart;
  final void Function(ScaleUpdateDetails)? onScaleUpdate;
  final void Function(ScaleEndDetails)? onScaleEnd;
  final HitTestBehavior? behavior;
  final Widget? child;

  const GestureDetector({
    super.key,
    this.onTap,
    this.onTapDown,
    this.onDoubleTap,
    this.onLongPress,
    this.onHorizontalDragDown,
    this.onHorizontalDragStart,
    this.onHorizontalDragUpdate,
    this.onHorizontalDragEnd,
    this.onVerticalDragDown,
    this.onVerticalDragUpdate,
    this.onPanDown,
    this.onPanStart,
    this.onPanUpdate,
    this.onPanEnd,
    this.onScaleStart,
    this.onScaleUpdate,
    this.onScaleEnd,
    this.behavior,
    this.child,
  });
}

class Semantics extends Widget {
  final String? label;
  final String? value;
  final String? hint;
  final bool? button;
  final bool? header;
  final bool? selected;
  final bool? checked;
  final bool? toggled;
  final bool? enabled;
  final bool? focused;
  final bool? liveRegion;
  final bool excludeSemantics;
  final Widget? child;

  const Semantics({
    super.key,
    this.label,
    this.value,
    this.hint,
    this.button,
    this.header,
    this.selected,
    this.checked,
    this.toggled,
    this.enabled,
    this.focused,
    this.liveRegion,
    this.excludeSemantics = false,
    this.child,
  });
}

class AnimatedDefaultTextStyle extends Widget {
  final TextStyle style;
  final Duration duration;
  final Curve curve;
  final Widget child;

  const AnimatedDefaultTextStyle({
    super.key,
    required this.style,
    required this.duration,
    this.curve = Curves.linear,
    required this.child,
  });
}

class DefaultTextStyle extends Widget {
  final TextStyle style;
  final TextAlign? textAlign;
  final bool softWrap;
  final TextOverflow overflow;
  final int? maxLines;
  final Widget child;

  const DefaultTextStyle({
    super.key,
    required this.style,
    this.textAlign,
    this.softWrap = true,
    this.overflow = TextOverflow.clip,
    this.maxLines,
    required this.child,
  });
}

class Image extends Widget {
  final String src;
  final double? width;
  final double? height;
  final BoxFit? fit;
  final Alignment alignment;
  final Color? color;
  final BlendMode? colorBlendMode;
  final String? semanticLabel;
  final bool matchTextDirection;
  final bool gaplessPlayback;
  final bool isAntiAlias;
  final int? cacheWidth;
  final int? cacheHeight;
  final Object? repeat;
  final Object? filterQuality;
  final Object? errorBuilder;
  final Object? loadingBuilder;
  final Object? frameBuilder;

  const Image.network(
    this.src, {
    super.key,
    this.width,
    this.height,
    this.fit,
    this.alignment = Alignment.center,
    this.color,
    this.colorBlendMode,
    this.semanticLabel,
    this.matchTextDirection = false,
    this.gaplessPlayback = false,
    this.isAntiAlias = false,
    this.cacheWidth,
    this.cacheHeight,
    this.repeat,
    this.filterQuality,
    this.errorBuilder,
    this.loadingBuilder,
    this.frameBuilder,
  });

  const Image.asset(
    this.src, {
    super.key,
    this.width,
    this.height,
    this.fit,
    this.alignment = Alignment.center,
    this.color,
    this.colorBlendMode,
    this.semanticLabel,
    this.matchTextDirection = false,
    this.gaplessPlayback = false,
    this.isAntiAlias = false,
    this.cacheWidth,
    this.cacheHeight,
    this.repeat,
    this.filterQuality,
    this.errorBuilder,
    this.loadingBuilder,
    this.frameBuilder,
  });
}

class FocusNode {
  FocusNode();
  void requestFocus() {}
  void unfocus() {}
  void dispose() {}
}

class TextEditingController {
  String text;
  TextEditingController({this.text = ''});
  void clear() => text = '';
  void dispose() {}
}

class MediaQueryData {
  final Size size;
  const MediaQueryData({this.size = const Size(390, 844)});
}

class MediaQuery {
  static MediaQueryData of(BuildContext context) => const MediaQueryData();
  static Size sizeOf(BuildContext context) => const Size(390, 844);
}

class NavigatorState {
  const NavigatorState();
  void pushNamed(String routeName, {Object? arguments}) {}
  void pushReplacementNamed(String routeName, {Object? arguments}) {}
  void pop([Object? result]) {}
}

class Navigator {
  static NavigatorState of(BuildContext context) => const NavigatorState();
  static Future<T?> pushNamed<T>(
    BuildContext context,
    String routeName, {
    Object? arguments,
  }) async => null;
  static Future<T?> pushReplacementNamed<T>(
    BuildContext context,
    String routeName, {
    Object? arguments,
  }) async => null;
  static void pop<T>(BuildContext context, [T? result]) {}
  static Future<bool> maybePop<T>(BuildContext context, [T? result]) async =>
      false;
  static bool canPop(BuildContext context) => false;
}

class AndroidView extends Widget {
  final String viewType;
  final Map<String, Object?>? creationParams;

  const AndroidView({super.key, required this.viewType, this.creationParams});
}

class UiKitView extends Widget {
  final String viewType;
  final Map<String, Object?>? creationParams;

  const UiKitView({super.key, required this.viewType, this.creationParams});
}

class HtmlElementView extends Widget {
  final String viewType;

  const HtmlElementView({super.key, required this.viewType});
}

class TableRow {
  final BoxDecoration? decoration;
  final List<Widget> children;
  const TableRow({this.decoration, this.children = const <Widget>[]});
}

abstract class TableColumnWidth {
  const TableColumnWidth();
}

class FractionColumnWidth extends TableColumnWidth {
  final double value;
  const FractionColumnWidth(this.value);
}

class FixedColumnWidth extends TableColumnWidth {
  final double value;
  const FixedColumnWidth(this.value);
}

class FlexColumnWidth extends TableColumnWidth {
  final double value;
  const FlexColumnWidth([this.value = 1.0]);
}

class IntrinsicColumnWidth extends TableColumnWidth {
  const IntrinsicColumnWidth();
}

enum TableCellVerticalAlignment { top, middle, bottom, baseline, fill }

class Table extends Widget {
  final List<TableRow> children;
  final Map<int, TableColumnWidth>? columnWidths;
  final TableColumnWidth defaultColumnWidth;
  final TableCellVerticalAlignment defaultVerticalAlignment;

  const Table({
    super.key,
    this.children = const <TableRow>[],
    this.columnWidths,
    this.defaultColumnWidth = const FlexColumnWidth(),
    this.defaultVerticalAlignment = TableCellVerticalAlignment.top,
  });
}

class TableCell extends Widget {
  final Widget child;
  const TableCell({super.key, required this.child});
}

class Localizations {
  static Locale localeOf(BuildContext context) => const Locale('en', 'US');
  static Widget override({
    Key? key,
    required BuildContext context,
    Locale? locale,
    Widget? child,
  }) => child!;
}

class Visibility extends Widget {
  final bool visible;
  final Widget child;
  final Widget replacement;

  const Visibility({
    super.key,
    this.visible = true,
    required this.child,
    this.replacement = const SizedBox.shrink(),
  });
}

class DraggableDetails {
  final bool wasAccepted;
  final Offset offset;
  const DraggableDetails({
    this.wasAccepted = false,
    this.offset = const Offset(0, 0),
  });
}

class Draggable<T extends Object> extends Widget {
  final T? data;
  final Widget child;
  final Widget? feedback;
  final Widget? childWhenDragging;
  final void Function()? onDragStarted;
  final void Function(DraggableDetails)? onDragEnd;
  final void Function(Offset)? onDraggableCanceled;
  final void Function()? onDragCompleted;

  const Draggable({
    super.key,
    this.data,
    required this.child,
    this.feedback,
    this.childWhenDragging,
    this.onDragStarted,
    this.onDragEnd,
    this.onDraggableCanceled,
    this.onDragCompleted,
  });
}

class DragTargetDetails<T> {
  final T data;
  final Offset offset;
  const DragTargetDetails({
    required this.data,
    this.offset = const Offset(0, 0),
  });
}

class DragTarget<T extends Object> extends Widget {
  final Widget Function(
    BuildContext context,
    List<T?> candidateData,
    List<dynamic> rejectedData,
  )
  builder;
  final bool Function(T? data)? onWillAccept;
  final bool Function(DragTargetDetails<T> details)? onWillAcceptWithDetails;
  final void Function(T data)? onAccept;
  final void Function(DragTargetDetails<T> details)? onAcceptWithDetails;
  final void Function(T? data)? onLeave;

  const DragTarget({
    super.key,
    required this.builder,
    this.onWillAccept,
    this.onWillAcceptWithDetails,
    this.onAccept,
    this.onAcceptWithDetails,
    this.onLeave,
  });
}

class FormState {
  const FormState();
  bool validate() => true;
  void save() {}
  void reset() {}
}

enum AutovalidateMode { disabled, always, onUserInteraction, onUnfocus }

class GlobalKey<T> extends Key {
  GlobalKey() : super('global');
  T? get currentState => null;
}

class Form extends Widget {
  final Widget child;
  final void Function()? onChanged;
  final AutovalidateMode? autovalidateMode;

  const Form({
    super.key,
    required this.child,
    this.onChanged,
    this.autovalidateMode,
  });

  static FormState of(BuildContext context) => const FormState();
  static FormState? maybeOf(BuildContext context) => null;
}

/// Embeds an MCP App (`<McpApp>`) in a host screen, or annotates a producer screen (`@McpApp(...)`).
class McpApp extends Widget {
  final String? id;
  final String uri;
  final String? server;
  final Object? format;
  final Object? displayMode;
  final Map<String, Object?>? input;
  final Map<String, Object?>? result;
  final Object? Function(Map<String, dynamic> event)? onToolCall;
  final void Function(Map<String, dynamic> event)? onMessage;
  final void Function(Map<String, dynamic> event)? onContextUpdate;
  final void Function(Map<String, dynamic> event)? onOpenLink;
  final void Function(Map<String, dynamic> event)? onLoad;
  final void Function(Map<String, dynamic> event)? onError;
  final bool prefersBorder;
  final String domain;
  final List<String> visibility;
  final List<String> permissions;
  final McpAppCsp csp;
  final List<McpAppEntrypoint> entrypoints;

  const McpApp({
    super.key,
    this.id,
    required this.uri,
    this.server,
    this.format,
    this.displayMode,
    this.input,
    this.result,
    this.onToolCall,
    this.onMessage,
    this.onContextUpdate,
    this.onOpenLink,
    this.onLoad,
    this.onError,
    this.prefersBorder = false,
    this.domain = '',
    this.visibility = const <String>[],
    this.permissions = const <String>[],
    this.csp = const McpAppCsp(),
    this.entrypoints = const <McpAppEntrypoint>[],
  });
}

class FractionallySizedBox extends Widget {
  final double? widthFactor;
  final double? heightFactor;
  final Alignment alignment;
  final Widget? child;

  const FractionallySizedBox({
    super.key,
    this.widthFactor,
    this.heightFactor,
    this.alignment = Alignment.center,
    this.child,
  });
}

class Builder extends Widget {
  final Widget Function(BuildContext context) builder;
  const Builder({super.key, required this.builder});
}

enum ConnectionState { none, waiting, active, done }

class AsyncSnapshot<T> {
  final ConnectionState connectionState;
  final T? data;
  final Object? error;
  const AsyncSnapshot({
    this.connectionState = ConnectionState.none,
    this.data,
    this.error,
  });
  bool get hasData => data != null;
  bool get hasError => error != null;
}

class FutureBuilder<T> extends Widget {
  final Future<T>? future;
  final T? initialData;
  final Widget Function(BuildContext context, AsyncSnapshot<T> snapshot)
  builder;

  const FutureBuilder({
    super.key,
    this.future,
    this.initialData,
    required this.builder,
  });
}

class StreamBuilder<T> extends Widget {
  final Stream<T>? stream;
  final T? initialData;
  final Widget Function(BuildContext context, AsyncSnapshot<T> snapshot)
  builder;

  const StreamBuilder({
    super.key,
    this.stream,
    this.initialData,
    required this.builder,
  });
}

class Flex extends Widget {
  final Axis direction;
  final MainAxisAlignment mainAxisAlignment;
  final MainAxisSize mainAxisSize;
  final CrossAxisAlignment crossAxisAlignment;
  final TextDirection? textDirection;
  final VerticalDirection verticalDirection;
  final TextBaseline? textBaseline;
  final Clip clipBehavior;
  final double spacing;
  final List<Widget> children;

  const Flex({
    super.key,
    required this.direction,
    this.mainAxisAlignment = MainAxisAlignment.start,
    this.mainAxisSize = MainAxisSize.max,
    this.crossAxisAlignment = CrossAxisAlignment.center,
    this.textDirection,
    this.verticalDirection = VerticalDirection.down,
    this.textBaseline,
    this.clipBehavior = Clip.none,
    this.spacing = 0.0,
    this.children = const <Widget>[],
  });
}

abstract class ScrollPhysics {
  final ScrollPhysics? parent;
  const ScrollPhysics({this.parent});
}

class NeverScrollableScrollPhysics extends ScrollPhysics {
  const NeverScrollableScrollPhysics({super.parent});
}

class BouncingScrollPhysics extends ScrollPhysics {
  const BouncingScrollPhysics({super.parent});
}

class ClampingScrollPhysics extends ScrollPhysics {
  const ClampingScrollPhysics({super.parent});
}

class AlwaysScrollableScrollPhysics extends ScrollPhysics {
  const AlwaysScrollableScrollPhysics({super.parent});
}

class ScrollController {
  ScrollController();
  Future<void> animateTo(
    double offset, {
    required Duration duration,
    required Curve curve,
  }) async {}
  void jumpTo(double value) {}
  void dispose() {}
}

class Scrollable {
  static Future<void> ensureVisible(
    BuildContext context, {
    double alignment = 0.0,
    Duration duration = Duration.zero,
    Curve curve = Curves.ease,
  }) async {}
}

class ListView extends Widget {
  final Axis scrollDirection;
  final EdgeInsets? padding;
  final bool shrinkWrap;
  final ScrollPhysics? physics;
  final ScrollController? controller;
  final List<Widget> children;

  const ListView({
    super.key,
    this.scrollDirection = Axis.vertical,
    this.padding,
    this.shrinkWrap = false,
    this.physics,
    this.controller,
    this.children = const <Widget>[],
  });

  const ListView.builder({
    super.key,
    this.scrollDirection = Axis.vertical,
    this.padding,
    this.shrinkWrap = false,
    this.physics,
    this.controller,
    int? itemCount,
    required Widget Function(BuildContext context, int index) itemBuilder,
  }) : children = const <Widget>[];

  const ListView.separated({
    super.key,
    this.scrollDirection = Axis.vertical,
    this.padding,
    this.shrinkWrap = false,
    this.physics,
    this.controller,
    required int itemCount,
    required Widget Function(BuildContext context, int index) itemBuilder,
    required Widget Function(BuildContext context, int index) separatorBuilder,
  }) : children = const <Widget>[];
}

/// A scroll view over slivers. A `SliverAppBar` as its first sliver is a
/// collapsing header (STATE_SEMANTICS.md §13); the other slivers are its
/// content (`SliverToBoxAdapter`, `SliverList.list`, `SliverFillRemaining`).
class CustomScrollView extends Widget {
  final ScrollController? controller;
  final ScrollPhysics? physics;
  final List<Widget> slivers;

  const CustomScrollView({
    super.key,
    this.controller,
    this.physics,
    this.slivers = const <Widget>[],
  });
}

class SliverToBoxAdapter extends Widget {
  final Widget? child;

  const SliverToBoxAdapter({super.key, this.child});
}

class SliverFillRemaining extends Widget {
  final bool hasScrollBody;
  final Widget? child;

  const SliverFillRemaining({super.key, this.hasScrollBody = true, this.child});
}

class SliverList extends Widget {
  final List<Widget> children;

  const SliverList.list({super.key, this.children = const <Widget>[]});
}

class SliverGridDelegateWithFixedCrossAxisCount {
  const SliverGridDelegateWithFixedCrossAxisCount({
    required int crossAxisCount,
    double mainAxisSpacing = 0.0,
    double crossAxisSpacing = 0.0,
    double childAspectRatio = 1.0,
    double? mainAxisExtent,
  });
}

class GridView extends Widget {
  final List<Widget> children;

  const GridView.count({
    super.key,
    required int crossAxisCount,
    double mainAxisSpacing = 0.0,
    double crossAxisSpacing = 0.0,
    double childAspectRatio = 1.0,
    EdgeInsets? padding,
    bool shrinkWrap = false,
    ScrollPhysics? physics,
    this.children = const <Widget>[],
  });

  const GridView.builder({
    super.key,
    required SliverGridDelegateWithFixedCrossAxisCount gridDelegate,
    int? itemCount,
    required Widget Function(BuildContext context, int index) itemBuilder,
    EdgeInsets? padding,
    bool shrinkWrap = false,
    ScrollPhysics? physics,
  }) : children = const <Widget>[];
}

class LayoutBuilder extends Widget {
  final Widget Function(BuildContext context, BoxConstraints constraints)
  builder;
  const LayoutBuilder({super.key, required this.builder});
}

class Curve {
  const Curve();
}

class Curves {
  static const Curve linear = Curve();
  static const Curve ease = Curve();
  static const Curve easeIn = Curve();
  static const Curve easeOut = Curve();
  static const Curve easeInOut = Curve();
  static const Curve easeInCubic = Curve();
  static const Curve easeOutCubic = Curve();
  static const Curve easeInOutCubic = Curve();
  static const Curve fastOutSlowIn = Curve();
  static const Curve bounceIn = Curve();
  static const Curve bounceOut = Curve();
  static const Curve bounceInOut = Curve();
  static const Curve elasticIn = Curve();
  static const Curve elasticOut = Curve();
  static const Curve elasticInOut = Curve();
  static const Curve decelerate = Curve();
}

class AnimatedContainer extends Widget {
  final Duration duration;
  final Curve curve;
  final Alignment? alignment;
  final EdgeInsets? padding;
  final EdgeInsets? margin;
  final Color? color;
  final BoxDecoration? decoration;
  final double? width;
  final double? height;
  final BoxConstraints? constraints;
  final Widget? child;

  const AnimatedContainer({
    super.key,
    required this.duration,
    this.curve = Curves.linear,
    this.alignment,
    this.padding,
    this.margin,
    this.color,
    this.decoration,
    this.width,
    this.height,
    this.constraints,
    this.child,
  });
}

class AnimatedOpacity extends Widget {
  final double opacity;
  final Duration duration;
  final Curve curve;
  final Widget? child;

  const AnimatedOpacity({
    super.key,
    required this.opacity,
    required this.duration,
    this.curve = Curves.linear,
    this.child,
  });
}

class AnimatedFractionallySizedBox extends Widget {
  final double? widthFactor;
  final double? heightFactor;
  final Alignment alignment;
  final Duration duration;
  final Curve curve;
  final Widget? child;

  const AnimatedFractionallySizedBox({
    super.key,
    this.widthFactor,
    this.heightFactor,
    this.alignment = Alignment.center,
    required this.duration,
    this.curve = Curves.linear,
    this.child,
  });
}

class MouseCursor {
  const MouseCursor();
}

class SystemMouseCursors {
  static const MouseCursor basic = MouseCursor();
  static const MouseCursor click = MouseCursor();
  static const MouseCursor text = MouseCursor();
  static const MouseCursor forbidden = MouseCursor();
  static const MouseCursor grab = MouseCursor();
}

class MouseRegion extends Widget {
  final void Function(Object event)? onEnter;
  final void Function(Object event)? onExit;
  final void Function(Object event)? onHover;
  final MouseCursor cursor;
  final Widget? child;

  const MouseRegion({
    super.key,
    this.onEnter,
    this.onExit,
    this.onHover,
    this.cursor = const MouseCursor(),
    this.child,
  });
}

// ---------------------------------------------------------------------------
// Explicit animations (`package:flutter/animation.dart`). `dartc` lowers a
// repeating `AnimationController` that drives a `CustomPainter` (through
// `repaint:`) to an animated `<canvas>`, and a repeating `Tween` read by a
// painted shape to SVG `<animate>`.
// ---------------------------------------------------------------------------

abstract class Listenable {
  const Listenable();
}

abstract class TickerProvider {
  const TickerProvider();
}

/// Mixed into a `State` that owns one `AnimationController`
/// (`class _S extends State<W> with SingleTickerProviderStateMixin`).
abstract class SingleTickerProviderStateMixin implements TickerProvider {}

/// Mixed into a `State` that owns several `AnimationController`s.
abstract class TickerProviderStateMixin implements TickerProvider {}

enum AnimationStatus { dismissed, forward, reverse, completed }

abstract class Animation<T> extends Listenable {
  const Animation();
  T get value;
  AnimationStatus get status;
}

class AlwaysStoppedAnimation<T> extends Animation<T> {
  @override
  final T value;
  const AlwaysStoppedAnimation(this.value);
  @override
  AnimationStatus get status => AnimationStatus.forward;
}

class AnimationController extends Animation<double> {
  AnimationController({
    double? value,
    Duration? duration,
    Duration? reverseDuration,
    String? debugLabel,
    double lowerBound = 0.0,
    double upperBound = 1.0,
    required TickerProvider vsync,
  });
  AnimationController.unbounded({
    double value = 0.0,
    Duration? duration,
    required TickerProvider vsync,
  });
  Duration? duration;
  Duration? get lastElapsedDuration => null;
  bool get isAnimating => false;
  double get value => 0;
  AnimationStatus get status => AnimationStatus.dismissed;
  void forward({double? from}) {}
  void reverse({double? from}) {}
  void repeat({
    double? min,
    double? max,
    bool reverse = false,
    Duration? period,
    int? count,
  }) {}
  void stop({bool canceled = true}) {}
  void reset() {}
  void dispose() {}
}

class Tween<T> {
  Tween({T? begin, T? end});
  Animation<T> animate(Animation<double> parent) => throw UnimplementedError();
  T transform(double t) => throw UnimplementedError();
}

class CurvedAnimation extends Animation<double> {
  CurvedAnimation({
    required Animation<double> parent,
    required Curve curve,
    Curve? reverseCurve,
  });
  double get value => 0;
  AnimationStatus get status => AnimationStatus.dismissed;
}

class AnimatedBuilder extends Widget {
  final Listenable animation;
  final Widget Function(BuildContext context, Widget? child) builder;
  final Widget? child;

  const AnimatedBuilder({
    super.key,
    required this.animation,
    required this.builder,
    this.child,
  });
}

class FadeTransition extends Widget {
  const FadeTransition({
    super.key,
    required Animation<double> opacity,
    Widget? child,
  });
}

class ScaleTransition extends Widget {
  const ScaleTransition({
    super.key,
    required Animation<double> scale,
    Alignment alignment = Alignment.center,
    Widget? child,
  });
}

class SlideTransition extends Widget {
  const SlideTransition({
    super.key,
    required Animation<Offset> position,
    bool transformHitTests = true,
    TextDirection? textDirection,
    Widget? child,
  });
}

class KeyedSubtree extends Widget {
  final Widget child;
  const KeyedSubtree({super.key, required this.child});
}

class IntrinsicHeight extends Widget {
  final Widget? child;
  const IntrinsicHeight({super.key, this.child});
}

class IntrinsicWidth extends Widget {
  final double? stepWidth;
  final double? stepHeight;
  final Widget? child;
  const IntrinsicWidth({
    super.key,
    this.stepWidth,
    this.stepHeight,
    this.child,
  });
}

class RepaintBoundary extends Widget {
  final Widget? child;
  const RepaintBoundary({super.key, this.child});
}

class AnimatedAlign extends Widget {
  final Alignment alignment;
  final Duration duration;
  final Curve curve;
  final double? heightFactor;
  final double? widthFactor;
  final void Function()? onEnd;
  final Widget? child;

  const AnimatedAlign({
    super.key,
    required this.alignment,
    required this.duration,
    this.curve = Curves.linear,
    this.heightFactor,
    this.widthFactor,
    this.onEnd,
    this.child,
  });
}

class AnimatedPadding extends Widget {
  final EdgeInsets padding;
  final Duration duration;
  final Curve curve;
  final void Function()? onEnd;
  final Widget? child;

  const AnimatedPadding({
    super.key,
    required this.padding,
    required this.duration,
    this.curve = Curves.linear,
    this.onEnd,
    this.child,
  });
}

class AnimatedScale extends Widget {
  final double scale;
  final Alignment alignment;
  final Duration duration;
  final Curve curve;
  final void Function()? onEnd;
  final Widget? child;

  const AnimatedScale({
    super.key,
    required this.scale,
    this.alignment = Alignment.center,
    required this.duration,
    this.curve = Curves.linear,
    this.onEnd,
    this.child,
  });
}

class AnimatedRotation extends Widget {
  final double turns;
  final Alignment alignment;
  final Duration duration;
  final Curve curve;
  final void Function()? onEnd;
  final Widget? child;

  const AnimatedRotation({
    super.key,
    required this.turns,
    this.alignment = Alignment.center,
    required this.duration,
    this.curve = Curves.linear,
    this.onEnd,
    this.child,
  });
}

class AnimatedSwitcher extends Widget {
  final Widget? child;
  final Duration duration;
  final Duration? reverseDuration;
  final Curve switchInCurve;
  final Curve switchOutCurve;
  final Object? transitionBuilder;
  final Object? layoutBuilder;

  const AnimatedSwitcher({
    super.key,
    this.child,
    required this.duration,
    this.reverseDuration,
    this.switchInCurve = Curves.linear,
    this.switchOutCurve = Curves.linear,
    this.transitionBuilder,
    this.layoutBuilder,
  });
}

enum CrossFadeState { showFirst, showSecond }

class AnimatedCrossFade extends Widget {
  final Widget firstChild;
  final Widget secondChild;
  final CrossFadeState crossFadeState;
  final Duration duration;
  final Duration? reverseDuration;
  final Curve firstCurve;
  final Curve secondCurve;
  final Curve sizeCurve;
  final Alignment alignment;
  final Object? layoutBuilder;

  const AnimatedCrossFade({
    super.key,
    required this.firstChild,
    required this.secondChild,
    required this.crossFadeState,
    required this.duration,
    this.reverseDuration,
    this.firstCurve = Curves.linear,
    this.secondCurve = Curves.linear,
    this.sizeCurve = Curves.linear,
    this.alignment = Alignment.topCenter,
    this.layoutBuilder,
  });
}

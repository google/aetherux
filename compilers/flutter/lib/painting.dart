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

/// Pure Flutter painting and geometry stubs (`Color`, `EdgeInsets`,
/// `BoxDecoration`, `BorderRadius`, `Border`, `TextStyle`, `Size`, `Offset`,
/// `Rect`, `RRect`, `Radius`, `Canvas`, `Paint`, `Path`).
library aether_flutter_painting;

class Offset {
  final double dx;
  final double dy;
  const Offset(this.dx, this.dy);
  static const Offset zero = Offset(0, 0);
  static Offset? lerp(Offset? a, Offset? b, double t) => Offset.zero;
}

class Size {
  final double width;
  final double height;
  const Size(this.width, this.height);
  const Size.fromHeight(this.height) : width = double.infinity;
  const Size.fromWidth(this.width) : height = double.infinity;
  const Size.square(double dimension) : width = dimension, height = dimension;
  static const Size zero = Size(0, 0);
  static const Size infinite = Size(double.infinity, double.infinity);
}

class Radius {
  final double x;
  final double y;
  const Radius.circular(double r) : x = r, y = r;
  const Radius.elliptical(this.x, this.y);
  static const Radius zero = Radius.circular(0);
}

class Rect {
  final double left;
  final double top;
  final double right;
  final double bottom;
  const Rect.fromLTRB(this.left, this.top, this.right, this.bottom);
  const Rect.fromLTWH(double left, double top, double width, double height)
    : left = left,
      top = top,
      right = left + width,
      bottom = top + height;
  factory Rect.fromCenter({
    required Offset center,
    required double width,
    required double height,
  }) => Rect.fromLTWH(
    center.dx - width / 2,
    center.dy - height / 2,
    width,
    height,
  );
  factory Rect.fromCircle({required Offset center, required double radius}) =>
      Rect.fromCenter(center: center, width: radius * 2, height: radius * 2);
  double get width => right - left;
  double get height => bottom - top;
}

class RRect {
  final Rect rect;
  final Radius tlRadius;
  const RRect.fromRectAndRadius(this.rect, Radius radius) : tlRadius = radius;
}

abstract class ImageProvider<T extends Object> {
  const ImageProvider();
}

class AssetImage extends ImageProvider<AssetImage> {
  final String assetName;
  final String? package;
  const AssetImage(this.assetName, {this.package});
}

class NetworkImage extends ImageProvider<NetworkImage> {
  final String url;
  final double scale;
  final Map<String, String>? headers;
  const NetworkImage(this.url, {this.scale = 1.0, this.headers});
}

class Color {
  final int value;
  const Color(this.value);
  const Color.fromARGB(int a, int r, int g, int b)
    : value =
          ((a & 0xff) << 24) |
          ((r & 0xff) << 16) |
          ((g & 0xff) << 8) |
          (b & 0xff);
  const Color.fromRGBO(int r, int g, int b, double opacity)
    : value = ((r & 0xff) << 16) | ((g & 0xff) << 8) | (b & 0xff);
  int get alpha => (value >> 24) & 0xff;
  int get red => (value >> 16) & 0xff;
  int get green => (value >> 8) & 0xff;
  int get blue => value & 0xff;
  double get a => alpha / 255.0;
  double get r => red / 255.0;
  double get g => green / 255.0;
  double get b => blue / 255.0;
  Color withAlpha(int a) => this;
  Color withRed(int r) => this;
  Color withGreen(int g) => this;
  Color withBlue(int b) => this;
  Color withOpacity(double opacity) => this;
  Color withValues({double? alpha, double? red, double? green, double? blue}) =>
      this;
  double computeLuminance() => 0.5;
  static Color? lerp(Color? a, Color? b, double t) => a ?? b;
}

class HSLColor {
  final double alpha;
  final double hue;
  final double saturation;
  final double lightness;
  const HSLColor.fromAHSL(
    this.alpha,
    this.hue,
    this.saturation,
    this.lightness,
  );
  factory HSLColor.fromColor(Color color) =>
      const HSLColor.fromAHSL(1.0, 0.0, 0.0, 0.5);
  HSLColor withAlpha(double alpha) =>
      HSLColor.fromAHSL(alpha, hue, saturation, lightness);
  HSLColor withHue(double hue) =>
      HSLColor.fromAHSL(alpha, hue, saturation, lightness);
  HSLColor withSaturation(double saturation) =>
      HSLColor.fromAHSL(alpha, hue, saturation, lightness);
  HSLColor withLightness(double lightness) =>
      HSLColor.fromAHSL(alpha, hue, saturation, lightness);
  Color toColor() => const Color(0xFF000000);
}

class FontWeight {
  final String weight;
  const FontWeight._(this.weight);
  static const FontWeight w100 = FontWeight._('100');
  static const FontWeight w200 = FontWeight._('200');
  static const FontWeight w300 = FontWeight._('300');
  static const FontWeight w400 = FontWeight._('400');
  static const FontWeight normal = FontWeight._('400');
  static const FontWeight w500 = FontWeight._('500');
  static const FontWeight w600 = FontWeight._('600');
  static const FontWeight w700 = FontWeight._('700');
  static const FontWeight bold = FontWeight._('700');
  static const FontWeight w800 = FontWeight._('800');
  static const FontWeight w900 = FontWeight._('900');
}

enum FontStyle { normal, italic }

enum TextAlign { left, right, center, justify, start, end }

enum TextDirection { rtl, ltr }

class Locale {
  final String languageCode;
  final String? countryCode;
  const Locale(this.languageCode, [this.countryCode]);
  String toLanguageTag() =>
      countryCode != null ? '$languageCode-$countryCode' : languageCode;
}

enum TextOverflow { clip, fade, ellipsis, visible }

enum TextBaseline { alphabetic, ideographic }

enum VerticalDirection { up, down }

enum TextDecorationStyle { solid, double, dotted, dashed, wavy }

class FontFeature {
  final String feature;
  final int value;
  const FontFeature(this.feature, [this.value = 1]);
  const FontFeature.tabularFigures() : feature = 'tnum', value = 1;
  const FontFeature.proportionalFigures() : feature = 'pnum', value = 1;
}

class TextDecoration {
  final String value;
  const TextDecoration._(this.value);
  static const TextDecoration none = TextDecoration._('none');
  static const TextDecoration underline = TextDecoration._('underline');
  static const TextDecoration overline = TextDecoration._('overline');
  static const TextDecoration lineThrough = TextDecoration._('line-through');
}

class Shadow {
  final Color color;
  final Offset offset;
  final double blurRadius;

  const Shadow({
    this.color = const Color(0xFF000000),
    this.offset = Offset.zero,
    this.blurRadius = 0.0,
  });
}

class TextStyle {
  final double? fontSize;
  final FontWeight? fontWeight;
  final FontStyle? fontStyle;
  final Color? color;
  final double? letterSpacing;
  final double? height;
  final String? fontFamily;
  final TextDecoration? decoration;
  final Color? decorationColor;
  final TextDecorationStyle? decorationStyle;
  final Color? backgroundColor;
  final List<Shadow>? shadows;
  final List<FontFeature>? fontFeatures;
  final TextOverflow? overflow;
  final TextBaseline? textBaseline;

  const TextStyle({
    this.fontSize,
    this.fontWeight,
    this.fontStyle,
    this.color,
    this.letterSpacing,
    this.height,
    this.fontFamily,
    this.decoration,
    this.decorationColor,
    this.decorationStyle,
    this.backgroundColor,
    this.shadows,
    this.fontFeatures,
    this.overflow,
    this.textBaseline,
  });

  TextStyle copyWith({
    double? fontSize,
    FontWeight? fontWeight,
    FontStyle? fontStyle,
    Color? color,
    double? letterSpacing,
    double? height,
    String? fontFamily,
    TextDecoration? decoration,
    Color? decorationColor,
    TextDecorationStyle? decorationStyle,
    Color? backgroundColor,
    List<Shadow>? shadows,
    List<FontFeature>? fontFeatures,
    TextOverflow? overflow,
    TextBaseline? textBaseline,
  }) => TextStyle(
    fontSize: fontSize ?? this.fontSize,
    fontWeight: fontWeight ?? this.fontWeight,
    fontStyle: fontStyle ?? this.fontStyle,
    color: color ?? this.color,
    letterSpacing: letterSpacing ?? this.letterSpacing,
    height: height ?? this.height,
    fontFamily: fontFamily ?? this.fontFamily,
    decoration: decoration ?? this.decoration,
    decorationColor: decorationColor ?? this.decorationColor,
    decorationStyle: decorationStyle ?? this.decorationStyle,
    backgroundColor: backgroundColor ?? this.backgroundColor,
    shadows: shadows ?? this.shadows,
    fontFeatures: fontFeatures ?? this.fontFeatures,
    overflow: overflow ?? this.overflow,
    textBaseline: textBaseline ?? this.textBaseline,
  );
}

class Alignment {
  final double x;
  final double y;
  const Alignment(this.x, this.y);
  static const Alignment topLeft = Alignment(-1.0, -1.0);
  static const Alignment topCenter = Alignment(0.0, -1.0);
  static const Alignment topRight = Alignment(1.0, -1.0);
  static const Alignment centerLeft = Alignment(-1.0, 0.0);
  static const Alignment center = Alignment(0.0, 0.0);
  static const Alignment centerRight = Alignment(1.0, 0.0);
  static const Alignment bottomLeft = Alignment(-1.0, 1.0);
  static const Alignment bottomCenter = Alignment(0.0, 1.0);
  static const Alignment bottomRight = Alignment(1.0, 1.0);
}

class EdgeInsets {
  final double left;
  final double top;
  final double right;
  final double bottom;

  static const EdgeInsets zero = EdgeInsets.all(0);

  const EdgeInsets.all(double value)
    : left = value,
      top = value,
      right = value,
      bottom = value;

  const EdgeInsets.symmetric({double horizontal = 0, double vertical = 0})
    : left = horizontal,
      right = horizontal,
      top = vertical,
      bottom = vertical;

  const EdgeInsets.only({
    this.left = 0,
    this.top = 0,
    this.right = 0,
    this.bottom = 0,
  });

  const EdgeInsets.fromLTRB(this.left, this.top, this.right, this.bottom);
}

class EdgeInsetsDirectional extends EdgeInsets {
  final double start;
  final double end;

  static const EdgeInsetsDirectional zero = EdgeInsetsDirectional.all(0);

  const EdgeInsetsDirectional.all(double value)
    : start = value,
      end = value,
      super.all(value);

  const EdgeInsetsDirectional.only({
    this.start = 0,
    super.top = 0,
    this.end = 0,
    super.bottom = 0,
  }) : super.only(left: start, right: end);

  const EdgeInsetsDirectional.fromSTEB(
    this.start,
    double top,
    this.end,
    double bottom,
  ) : super.fromLTRB(start, top, end, bottom);
}

class BorderRadius {
  final Radius topLeft;
  final Radius topRight;
  final Radius bottomLeft;
  final Radius bottomRight;

  static const BorderRadius zero = BorderRadius.all(Radius.zero);

  const BorderRadius.all(Radius radius)
    : topLeft = radius,
      topRight = radius,
      bottomLeft = radius,
      bottomRight = radius;

  BorderRadius.circular(double radius) : this.all(Radius.circular(radius));

  const BorderRadius.only({
    this.topLeft = Radius.zero,
    this.topRight = Radius.zero,
    this.bottomLeft = Radius.zero,
    this.bottomRight = Radius.zero,
  });

  const BorderRadius.horizontal({
    Radius left = Radius.zero,
    Radius right = Radius.zero,
  }) : topLeft = left,
       bottomLeft = left,
       topRight = right,
       bottomRight = right;

  const BorderRadius.vertical({
    Radius top = Radius.zero,
    Radius bottom = Radius.zero,
  }) : topLeft = top,
       topRight = top,
       bottomLeft = bottom,
       bottomRight = bottom;
}

class BorderRadiusDirectional extends BorderRadius {
  final Radius topStart;
  final Radius topEnd;
  final Radius bottomStart;
  final Radius bottomEnd;

  const BorderRadiusDirectional.only({
    this.topStart = Radius.zero,
    this.topEnd = Radius.zero,
    this.bottomStart = Radius.zero,
    this.bottomEnd = Radius.zero,
  }) : super.only(
         topLeft: topStart,
         topRight: topEnd,
         bottomLeft: bottomStart,
         bottomRight: bottomEnd,
       );
}

enum BorderStyle { none, solid }

class BorderSide {
  final double width;
  final Color color;
  final BorderStyle style;
  const BorderSide({
    this.width = 1.0,
    this.color = const Color(0xFFE2E8F0),
    this.style = BorderStyle.solid,
  });
  static const BorderSide none = BorderSide(width: 0, style: BorderStyle.none);
}

class Border {
  final BorderSide? top;
  final BorderSide? right;
  final BorderSide? bottom;
  final BorderSide? left;

  const Border({this.top, this.right, this.bottom, this.left});

  const Border.fromBorderSide(BorderSide side)
    : top = side,
      right = side,
      bottom = side,
      left = side;

  factory Border.all({
    double width = 1.0,
    Color color = const Color(0xFFE2E8F0),
    BorderStyle style = BorderStyle.solid,
  }) {
    final side = BorderSide(width: width, color: color, style: style);
    return Border(top: side, right: side, bottom: side, left: side);
  }
}

class BorderDirectional extends Border {
  final BorderSide? start;
  final BorderSide? end;

  const BorderDirectional({super.top, this.start, this.end, super.bottom})
    : super(left: start, right: end);
}

class BoxShadow {
  final Color color;
  final Offset offset;
  final double blurRadius;
  final double spreadRadius;

  const BoxShadow({
    this.color = const Color(0x33000000),
    this.offset = Offset.zero,
    this.blurRadius = 0.0,
    this.spreadRadius = 0.0,
  });
}

class Shader {
  const Shader();
}

enum TileMode { clamp, repeated, mirror, decal }

abstract class Gradient {
  const Gradient();
  Shader createShader(Rect rect) => const Shader();
}

class LinearGradient extends Gradient {
  final Alignment begin;
  final Alignment end;
  final List<Color> colors;
  final List<double>? stops;
  final TileMode tileMode;

  const LinearGradient({
    this.begin = Alignment.centerLeft,
    this.end = Alignment.centerRight,
    required this.colors,
    this.stops,
    this.tileMode = TileMode.clamp,
  });
}

class RadialGradient extends Gradient {
  final Alignment center;
  final double radius;
  final List<Color> colors;
  final List<double>? stops;
  final TileMode tileMode;

  const RadialGradient({
    this.center = Alignment.center,
    this.radius = 0.5,
    required this.colors,
    this.stops,
    this.tileMode = TileMode.clamp,
  });
}

class SweepGradient extends Gradient {
  final Alignment center;
  final double startAngle;
  final double endAngle;
  final List<Color> colors;
  final List<double>? stops;
  final TileMode tileMode;

  const SweepGradient({
    this.center = Alignment.center,
    this.startAngle = 0.0,
    this.endAngle = 6.283185307179586,
    required this.colors,
    this.stops,
    this.tileMode = TileMode.clamp,
  });
}

enum BoxShape { rectangle, circle }

class BoxDecoration {
  final Color? color;
  final BorderRadius? borderRadius;
  final Border? border;
  final List<BoxShadow>? boxShadow;
  final Gradient? gradient;
  final BoxShape shape;

  const BoxDecoration({
    this.color,
    this.borderRadius,
    this.border,
    this.boxShadow,
    this.gradient,
    this.shape = BoxShape.rectangle,
  });

  BoxDecoration copyWith({
    Color? color,
    BorderRadius? borderRadius,
    Border? border,
    List<BoxShadow>? boxShadow,
    Gradient? gradient,
    BoxShape? shape,
  }) => BoxDecoration(
    color: color ?? this.color,
    borderRadius: borderRadius ?? this.borderRadius,
    border: border ?? this.border,
    boxShadow: boxShadow ?? this.boxShadow,
    gradient: gradient ?? this.gradient,
    shape: shape ?? this.shape,
  );
}

enum PaintingStyle { fill, stroke }

enum StrokeCap { butt, round, square }

enum StrokeJoin { miter, round, bevel }

enum BlurStyle { normal, solid, outer, inner }

enum FilterQuality { none, low, medium, high }

enum BlendMode {
  clear,
  src,
  dst,
  srcOver,
  dstOver,
  srcIn,
  dstIn,
  srcOut,
  dstOut,
  srcATop,
  dstATop,
  xor,
  plus,
  modulate,
  screen,
  overlay,
  darken,
  lighten,
  colorDodge,
  colorBurn,
  hardLight,
  softLight,
  difference,
  exclusion,
  multiply,
  hue,
  saturation,
  color,
  luminosity,
}

class MaskFilter {
  final BlurStyle _style;
  final double _sigma;
  const MaskFilter.blur(this._style, this._sigma);
}

class Paint {
  Color color = const Color(0xFF000000);
  PaintingStyle style = PaintingStyle.fill;
  double strokeWidth = 1.0;
  StrokeCap strokeCap = StrokeCap.butt;
  StrokeJoin strokeJoin = StrokeJoin.miter;
  Shader? shader;
  MaskFilter? maskFilter;
  BlendMode? blendMode;
  FilterQuality? filterQuality;
  bool isAntiAlias = true;
  Paint();
}

class Path {
  Path();
  void moveTo(double x, double y) {}
  void lineTo(double x, double y) {}
  void quadraticBezierTo(double x1, double y1, double x2, double y2) {}
  void cubicTo(
    double x1,
    double y1,
    double x2,
    double y2,
    double x3,
    double y3,
  ) {}
  void close() {}
}

class Canvas {
  const Canvas();
  void drawLine(Offset p1, Offset p2, Paint paint) {}
  void drawRect(Rect rect, Paint paint) {}
  void drawRRect(RRect rrect, Paint paint) {}
  void drawCircle(Offset c, double radius, Paint paint) {}
  void drawOval(Rect rect, Paint paint) {}
  void drawArc(
    Rect rect,
    double startAngle,
    double sweepAngle,
    bool useCenter,
    Paint paint,
  ) {}
  void drawPath(Path path, Paint paint) {}
}

/// Lays out and paints text onto a [Canvas] (in a `CustomPainter`).
class TextPainter {
  TextPainter({
    InlineSpan? text,
    TextAlign textAlign = TextAlign.start,
    TextDirection? textDirection,
    int? maxLines,
    String? ellipsis,
  });
  double get width => 0;
  double get height => 0;
  void layout({double minWidth = 0.0, double maxWidth = double.infinity}) {}
  void paint(Canvas canvas, Offset offset) {}
}

abstract class CustomPainter {
  /// `repaint`: repaints whenever it notifies (an `AnimationController`).
  const CustomPainter({Listenable? repaint});
  void paint(Canvas canvas, Size size);
  bool shouldRepaint(covariant CustomPainter oldDelegate);
}

abstract class ShapeBorder {
  const ShapeBorder();
}

class StadiumBorder extends ShapeBorder {
  final BorderSide side;
  const StadiumBorder({this.side = BorderSide.none});
}

class CircleBorder extends ShapeBorder {
  final BorderSide side;
  const CircleBorder({this.side = BorderSide.none});
}

class RoundedRectangleBorder extends ShapeBorder {
  final BorderRadius borderRadius;
  final BorderSide side;
  const RoundedRectangleBorder({
    this.borderRadius = BorderRadius.zero,
    this.side = BorderSide.none,
  });
  RoundedRectangleBorder.circular(double radius, {this.side = BorderSide.none})
    : borderRadius = BorderRadius.circular(radius);
}

class RoundedRectangle extends ShapeBorder {
  final BorderRadius borderRadius;
  final BorderSide side;
  const RoundedRectangle({
    this.borderRadius = BorderRadius.zero,
    this.side = BorderSide.none,
  });
  RoundedRectangle.circular(double radius, {this.side = BorderSide.none})
    : borderRadius = BorderRadius.circular(radius);
  RoundedRectangle.round({double radius = 8.0, this.side = BorderSide.none})
    : borderRadius = BorderRadius.circular(radius);
}

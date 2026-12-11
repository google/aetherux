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

/// Pure-Flutter Material authoring stubs for static analysis and IDE completion.
library aether_flutter_material;

import 'painting.dart';
import 'widgets.dart';

export 'painting.dart';
export 'widgets.dart';

enum Brightness { dark, light }

enum TargetPlatform { android, fuchsia, iOS, linux, macOS, windows }

class VisualDensity {
  final double horizontal;
  final double vertical;
  const VisualDensity({this.horizontal = 0.0, this.vertical = 0.0});
  static const double minimumDensity = -4.0;
  static const VisualDensity standard = VisualDensity();
  static const VisualDensity compact = VisualDensity(
    horizontal: -2.0,
    vertical: -2.0,
  );
}

class Colors {
  static const Color transparent = Color(0x00000000);
  static const Color black = Color(0xFF000000);
  static const Color black87 = Color(0xDD000000);
  static const Color black54 = Color(0x8A000000);
  static const Color black45 = Color(0x73000000);
  static const Color black38 = Color(0x61000000);
  static const Color black26 = Color(0x42000000);
  static const Color black12 = Color(0x1F000000);
  static const Color white = Color(0xFFFFFFFF);
  static const Color white70 = Color(0xB3FFFFFF);
  static const Color white60 = Color(0x99FFFFFF);
  static const Color white54 = Color(0x8AFFFFFF);
  static const Color white38 = Color(0x62FFFFFF);
  static const Color white24 = Color(0x3DFFFFFF);
  static const Color white12 = Color(0x1FFFFFFF);
  static const Color white10 = Color(0x1AFFFFFF);
  static const Color red = Color(0xFFF44336);
  static const Color pink = Color(0xFFE91E63);
  static const Color purple = Color(0xFF9C27B0);
  static const Color deepPurple = Color(0xFF673AB7);
  static const Color indigo = Color(0xFF3F51B5);
  static const Color blue = Color(0xFF2196F3);
  static const Color lightBlue = Color(0xFF03A9F4);
  static const Color cyan = Color(0xFF00BCD4);
  static const Color teal = Color(0xFF009688);
  static const Color green = Color(0xFF4CAF50);
  static const Color lightGreen = Color(0xFF8BC34A);
  static const Color amber = Color(0xFFFFC107);
  static const Color orange = Color(0xFFFF9800);
  static const Color deepOrange = Color(0xFFFF5722);
  static const Color grey = Color(0xFF9E9E9E);
  static const Color blueGrey = Color(0xFF607D8B);
}

class ColorScheme {
  final Color primary;
  final Color onPrimary;
  final Color primaryContainer;
  final Color surface;
  final Color onSurface;
  final Color onSurfaceVariant;
  final Color surfaceContainerLow;
  final Color outlineVariant;
  final Color error;

  const ColorScheme({
    this.primary = const Color(0xFF4F46E5),
    this.onPrimary = const Color(0xFFFFFFFF),
    this.primaryContainer = const Color(0xFFE0E7FF),
    this.surface = const Color(0xFFFFFFFF),
    this.onSurface = const Color(0xFF0F172A),
    this.onSurfaceVariant = const Color(0xFF64748B),
    this.surfaceContainerLow = const Color(0xFFF8FAFC),
    this.outlineVariant = const Color(0xFFE2E8F0),
    this.error = const Color(0xFFDC2626),
  });
}

class TextTheme {
  final TextStyle? displayLarge;
  final TextStyle? displayMedium;
  final TextStyle? displaySmall;
  final TextStyle? headlineLarge;
  final TextStyle? headlineMedium;
  final TextStyle? headlineSmall;
  final TextStyle? titleLarge;
  final TextStyle? titleMedium;
  final TextStyle? titleSmall;
  final TextStyle? bodyLarge;
  final TextStyle? bodyMedium;
  final TextStyle? bodySmall;
  final TextStyle? labelLarge;
  final TextStyle? labelMedium;
  final TextStyle? labelSmall;

  const TextTheme({
    this.displayLarge,
    this.displayMedium,
    this.displaySmall,
    this.headlineLarge,
    this.headlineMedium,
    this.headlineSmall,
    this.titleLarge,
    this.titleMedium,
    this.titleSmall,
    this.bodyLarge,
    this.bodyMedium,
    this.bodySmall,
    this.labelLarge,
    this.labelMedium,
    this.labelSmall,
  });
}

class ThemeData {
  final Brightness brightness;
  final TargetPlatform platform;
  final ColorScheme colorScheme;
  final TextTheme textTheme;
  final Color? scaffoldBackgroundColor;
  final Color? primaryColor;
  final Color? primarySwatch;
  final String? fontFamily;
  final Color? cardColor;
  final Color? dividerColor;
  final Color? canvasColor;
  final Color? dialogBackgroundColor;
  final bool? useMaterial3;
  final VisualDensity? visualDensity;
  final Color? splashColor;
  final Color? highlightColor;
  final Color? hoverColor;
  final Color? focusColor;
  final Color? disabledColor;
  final Color? hintColor;
  final Color? shadowColor;
  final Color? surfaceTintColor;
  final Color? colorSchemeSeed;
  final Object? appBarTheme;
  final IconThemeData? iconTheme;

  const ThemeData({
    this.brightness = Brightness.light,
    this.platform = TargetPlatform.android,
    this.colorScheme = const ColorScheme(),
    this.textTheme = const TextTheme(),
    this.scaffoldBackgroundColor,
    this.primaryColor,
    this.primarySwatch,
    this.fontFamily,
    this.cardColor,
    this.dividerColor,
    this.canvasColor,
    this.dialogBackgroundColor,
    this.useMaterial3,
    this.visualDensity,
    this.splashColor,
    this.highlightColor,
    this.hoverColor,
    this.focusColor,
    this.disabledColor,
    this.hintColor,
    this.shadowColor,
    this.surfaceTintColor,
    this.colorSchemeSeed,
    this.appBarTheme,
    this.iconTheme,
  });
}

class TimeOfDay {
  final int hour;
  final int minute;
  const TimeOfDay({required this.hour, required this.minute});
  factory TimeOfDay.now() => const TimeOfDay(hour: 12, minute: 0);
  factory TimeOfDay.fromDateTime(DateTime time) =>
      TimeOfDay(hour: time.hour, minute: time.minute);
  String format(BuildContext context) => '12:00 PM';
}

class Theme {
  static ThemeData of(BuildContext context) => const ThemeData();
}

class IconData {
  final String name;
  const IconData(this.name);
}

class Icons {
  static const IconData star = IconData('star');
  static const IconData star_border = IconData('star_border');
  static const IconData star_half = IconData('star_half');
  static const IconData arrow_back = IconData('arrow_back');
  static const IconData arrow_forward = IconData('arrow_forward');
  static const IconData chevron_left = IconData('chevron_left');
  static const IconData chevron_right = IconData('chevron_right');
  static const IconData expand_more = IconData('expand_more');
  static const IconData expand_less = IconData('expand_less');
  static const IconData check = IconData('check');
  static const IconData check_circle = IconData('check_circle');
  static const IconData check_circle_outline = IconData('check_circle_outline');
  static const IconData close = IconData('close');
  static const IconData cancel = IconData('cancel');
  static const IconData add = IconData('add');
  static const IconData remove = IconData('remove');
  static const IconData delete = IconData('delete');
  static const IconData delete_outline = IconData('delete_outline');
  static const IconData edit = IconData('edit');
  static const IconData search = IconData('search');
  static const IconData settings = IconData('settings');
  static const IconData tune = IconData('tune');
  static const IconData favorite = IconData('favorite');
  static const IconData favorite_border = IconData('favorite_border');
  static const IconData home = IconData('home');
  static const IconData person = IconData('person');
  static const IconData notifications = IconData('notifications');
  static const IconData info = IconData('info');
  static const IconData info_outline = IconData('info_outline');
  static const IconData warning = IconData('warning');
  static const IconData warning_amber = IconData('warning_amber');
  static const IconData error = IconData('error');
  static const IconData error_outline = IconData('error_outline');
  static const IconData refresh = IconData('refresh');
  static const IconData share = IconData('share');
  static const IconData copy = IconData('copy');
  static const IconData content_copy = IconData('content_copy');
  static const IconData camera_alt = IconData('camera_alt');
  static const IconData play_arrow = IconData('play_arrow');
  static const IconData pause = IconData('pause');
  static const IconData volume_up = IconData('volume_up');
  static const IconData drag_indicator = IconData('drag_indicator');
}

class Icon extends Widget {
  final Object? icon;
  final double? size;
  final double? fill;
  final double? weight;
  final double? grade;
  final double? opticalSize;
  final Color? color;
  final String? semanticLabel;
  final TextDirection? textDirection;
  final bool? matchTextDirection;

  const Icon(
    this.icon, {
    super.key,
    this.size,
    this.fill,
    this.weight,
    this.grade,
    this.opticalSize,
    this.color,
    this.semanticLabel,
    this.textDirection,
    this.matchTextDirection,
  });
}

class ImageIcon extends Widget {
  final ImageProvider? image;
  final double? size;
  final Color? color;
  final String? semanticLabel;

  const ImageIcon(
    this.image, {
    super.key,
    this.size,
    this.color,
    this.semanticLabel,
  });
}

class Scaffold extends Widget {
  final Widget? appBar;
  final Widget? body;
  final Widget? bottomNavigationBar;
  final Widget? floatingActionButton;
  final Widget? drawer;
  final Widget? endDrawer;
  final Color? backgroundColor;
  final void Function(bool isOpened)? onDrawerChanged;
  final void Function(bool isOpened)? onEndDrawerChanged;

  const Scaffold({
    super.key,
    this.appBar,
    this.body,
    this.bottomNavigationBar,
    this.floatingActionButton,
    this.drawer,
    this.endDrawer,
    this.backgroundColor,
    this.onDrawerChanged,
    this.onEndDrawerChanged,
  });

  static ScaffoldState of(BuildContext context) => const ScaffoldState();
}

class ScaffoldState {
  const ScaffoldState();
  void openDrawer() {}
  void openEndDrawer() {}
  void closeDrawer() {}
  void closeEndDrawer() {}
}

enum SnackBarBehavior { fixed, floating }

class SnackBarAction extends Widget {
  final String label;
  final Color? textColor;
  final Color? disabledTextColor;
  final void Function() onPressed;

  const SnackBarAction({
    super.key,
    required this.label,
    this.textColor,
    this.disabledTextColor,
    required this.onPressed,
  });
}

class SnackBar extends Widget {
  final Widget content;
  final Color? backgroundColor;
  final double? elevation;
  final EdgeInsets? margin;
  final EdgeInsets? padding;
  final double? width;
  final ShapeBorder? shape;
  final SnackBarBehavior? behavior;
  final SnackBarAction? action;
  final Duration duration;

  const SnackBar({
    super.key,
    required this.content,
    this.backgroundColor,
    this.elevation,
    this.margin,
    this.padding,
    this.width,
    this.shape,
    this.behavior,
    this.action,
    this.duration = const Duration(seconds: 4),
  });
}

class ScaffoldMessengerState {
  const ScaffoldMessengerState();
  void showSnackBar(SnackBar snackBar) {}
  void hideCurrentSnackBar() {}
  void clearSnackBars() {}
}

class ScaffoldMessenger extends Widget {
  final Widget child;
  const ScaffoldMessenger({super.key, required this.child});
  static ScaffoldMessengerState of(BuildContext context) =>
      const ScaffoldMessengerState();
}

class AppBar extends Widget {
  final Widget? leading;
  final bool automaticallyImplyLeading;
  final Widget? title;
  final List<Widget>? actions;
  final Color? backgroundColor;
  final Color? foregroundColor;
  final Color? shadowColor;
  final Color? surfaceTintColor;
  final double? elevation;
  final double? scrolledUnderElevation;
  final ShapeBorder? shape;
  final bool? centerTitle;
  final double? titleSpacing;
  final double? toolbarHeight;
  final double? leadingWidth;
  final TextStyle? titleTextStyle;
  final Widget? bottom;

  const AppBar({
    super.key,
    this.leading,
    this.automaticallyImplyLeading = true,
    this.title,
    this.actions,
    this.backgroundColor,
    this.foregroundColor,
    this.shadowColor,
    this.surfaceTintColor,
    this.elevation,
    this.scrolledUnderElevation,
    this.shape,
    this.centerTitle,
    this.titleSpacing,
    this.toolbarHeight,
    this.leadingWidth,
    this.titleTextStyle,
    this.bottom,
  });
}

/// A sliver app bar: in a `CustomScrollView` it collapses with the scroll
/// (STATE_SEMANTICS.md §13). `.large` / `.medium` draw the Material 3 large
/// and medium titles; `pinned` keeps the toolbar row, `floating` brings the
/// bar back on any reverse scroll.
class SliverAppBar extends Widget {
  final Widget? leading;
  final Widget? title;
  final List<Widget>? actions;
  final bool pinned;
  final bool floating;
  final bool snap;
  final double? expandedHeight;
  final Color? backgroundColor;

  const SliverAppBar({
    super.key,
    this.leading,
    this.title,
    this.actions,
    this.pinned = false,
    this.floating = false,
    this.snap = false,
    this.expandedHeight,
    this.backgroundColor,
  });

  const SliverAppBar.medium({
    super.key,
    this.leading,
    this.title,
    this.actions,
    this.pinned = true,
    this.floating = false,
    this.snap = false,
    this.expandedHeight,
    this.backgroundColor,
  });

  const SliverAppBar.large({
    super.key,
    this.leading,
    this.title,
    this.actions,
    this.pinned = true,
    this.floating = false,
    this.snap = false,
    this.expandedHeight,
    this.backgroundColor,
  });
}

class Card extends Widget {
  final Color? color;
  final Color? shadowColor;
  final Color? surfaceTintColor;
  final double? elevation;
  final ShapeBorder? shape;
  final bool borderOnForeground;
  final EdgeInsets? margin;
  final Clip? clipBehavior;
  final Widget? child;

  const Card({
    super.key,
    this.color,
    this.shadowColor,
    this.surfaceTintColor,
    this.elevation,
    this.shape,
    this.borderOnForeground = true,
    this.margin,
    this.clipBehavior,
    this.child,
  });
}

class Divider extends Widget {
  final double? height;
  final double? thickness;
  final double? indent;
  final double? endIndent;
  final Color? color;

  const Divider({
    super.key,
    this.height,
    this.thickness,
    this.indent,
    this.endIndent,
    this.color,
  });
}

class VerticalDivider extends Widget {
  final double? width;
  final double? thickness;
  final double? indent;
  final double? endIndent;
  final Color? color;

  const VerticalDivider({
    super.key,
    this.width,
    this.thickness,
    this.indent,
    this.endIndent,
    this.color,
  });
}

class CircleAvatar extends Widget {
  final double? radius;
  final Color? backgroundColor;
  final Color? foregroundColor;
  final Widget? child;

  const CircleAvatar({
    super.key,
    this.radius,
    this.backgroundColor,
    this.foregroundColor,
    this.child,
  });
}

class ListTile extends Widget {
  final Widget? leading;
  final Widget? title;
  final Widget? subtitle;
  final Widget? trailing;
  final bool? dense;
  final VisualDensity? visualDensity;
  final ShapeBorder? shape;
  final EdgeInsets? contentPadding;
  final bool enabled;
  final void Function()? onTap;
  final bool selected;
  final Color? selectedColor;
  final Color? selectedTileColor;
  final Color? tileColor;
  final double? horizontalTitleGap;
  final double? minVerticalPadding;
  final double? minLeadingWidth;

  const ListTile({
    super.key,
    this.leading,
    this.title,
    this.subtitle,
    this.trailing,
    this.dense,
    this.visualDensity,
    this.shape,
    this.contentPadding,
    this.enabled = true,
    this.onTap,
    this.selected = false,
    this.selectedColor,
    this.selectedTileColor,
    this.tileColor,
    this.horizontalTitleGap,
    this.minVerticalPadding,
    this.minLeadingWidth,
  });
}

class ButtonStyle {
  final Object? textStyle;
  final Object? backgroundColor;
  final Object? foregroundColor;
  final Object? overlayColor;
  final Object? shadowColor;
  final Object? surfaceTintColor;
  final Object? elevation;
  final Object? padding;
  final Object? minimumSize;
  final Object? fixedSize;
  final Object? maximumSize;
  final Object? side;
  final Object? shape;
  final VisualDensity? visualDensity;
  final Object? tapTargetSize;
  final Alignment? alignment;

  const ButtonStyle({
    this.textStyle,
    this.backgroundColor,
    this.foregroundColor,
    this.overlayColor,
    this.shadowColor,
    this.surfaceTintColor,
    this.elevation,
    this.padding,
    this.minimumSize,
    this.fixedSize,
    this.maximumSize,
    this.side,
    this.shape,
    this.visualDensity,
    this.tapTargetSize,
    this.alignment,
  });
}

enum IconAlignment { start, end }

enum MaterialTapTargetSize { padded, shrinkWrap }

enum WidgetState {
  hovered,
  focused,
  pressed,
  dragged,
  selected,
  scrolledUnder,
  disabled,
  error,
}

typedef MaterialState = WidgetState;

class WidgetStateProperty<T> {
  const WidgetStateProperty();
  static WidgetStateProperty<T> all<T>(T value) =>
      WidgetStatePropertyAll<T>(value);
  static WidgetStateProperty<T> resolveWith<T>(
    T Function(Set<WidgetState> states) callback,
  ) => const WidgetStateProperty();
}

typedef MaterialStateProperty<T> = WidgetStateProperty<T>;

class WidgetStatePropertyAll<T> extends WidgetStateProperty<T> {
  final T value;
  const WidgetStatePropertyAll(this.value);
}

class ElevatedButton extends Widget {
  final void Function()? onPressed;
  final ButtonStyle? style;
  final Widget? icon;
  final IconAlignment? iconAlignment;
  final Widget child;

  const ElevatedButton({
    super.key,
    required this.onPressed,
    this.style,
    required this.child,
  }) : icon = null,
       iconAlignment = null;

  const ElevatedButton.icon({
    super.key,
    required this.onPressed,
    this.style,
    required Widget this.icon,
    required Widget label,
    this.iconAlignment,
  }) : child = label;

  static ButtonStyle styleFrom({
    Color? backgroundColor,
    Color? foregroundColor,
    Color? disabledBackgroundColor,
    Color? disabledForegroundColor,
    Color? shadowColor,
    Color? surfaceTintColor,
    Color? overlayColor,
    Color? iconColor,
    double? iconSize,
    EdgeInsets? padding,
    BorderSide? side,
    double? elevation,
    Size? minimumSize,
    Size? fixedSize,
    Size? maximumSize,
    Object? shape,
    TextStyle? textStyle,
    VisualDensity? visualDensity,
    Object? tapTargetSize,
    Alignment? alignment,
  }) => ButtonStyle(
    backgroundColor: backgroundColor,
    foregroundColor: foregroundColor,
    padding: padding,
    side: side,
    elevation: elevation,
  );
}

class FilledButton extends ElevatedButton {
  const FilledButton({
    super.key,
    required super.onPressed,
    super.style,
    required super.child,
  });
  const FilledButton.tonal({
    super.key,
    required super.onPressed,
    super.style,
    required super.child,
  });
  const FilledButton.icon({
    super.key,
    required super.onPressed,
    super.style,
    required super.icon,
    required super.label,
    super.iconAlignment,
  }) : super.icon();
  const FilledButton.tonalIcon({
    super.key,
    required super.onPressed,
    super.style,
    required super.icon,
    required super.label,
    super.iconAlignment,
  }) : super.icon();

  static ButtonStyle styleFrom({
    Color? backgroundColor,
    Color? foregroundColor,
    Color? disabledBackgroundColor,
    Color? disabledForegroundColor,
    Color? shadowColor,
    Color? surfaceTintColor,
    Color? overlayColor,
    Color? iconColor,
    double? iconSize,
    EdgeInsets? padding,
    BorderSide? side,
    double? elevation,
    Size? minimumSize,
    Size? fixedSize,
    Size? maximumSize,
    Object? shape,
    TextStyle? textStyle,
    VisualDensity? visualDensity,
    Object? tapTargetSize,
    Alignment? alignment,
  }) => ElevatedButton.styleFrom(
    backgroundColor: backgroundColor,
    foregroundColor: foregroundColor,
    padding: padding,
    side: side,
    elevation: elevation,
  );
}

class OutlinedButton extends ElevatedButton {
  const OutlinedButton({
    super.key,
    required super.onPressed,
    super.style,
    required super.child,
  });
  const OutlinedButton.icon({
    super.key,
    required super.onPressed,
    super.style,
    required super.icon,
    required super.label,
    super.iconAlignment,
  }) : super.icon();

  static ButtonStyle styleFrom({
    Color? backgroundColor,
    Color? foregroundColor,
    Color? disabledBackgroundColor,
    Color? disabledForegroundColor,
    Color? shadowColor,
    Color? surfaceTintColor,
    Color? overlayColor,
    Color? iconColor,
    double? iconSize,
    EdgeInsets? padding,
    BorderSide? side,
    double? elevation,
    Size? minimumSize,
    Size? fixedSize,
    Size? maximumSize,
    Object? shape,
    TextStyle? textStyle,
    VisualDensity? visualDensity,
    Object? tapTargetSize,
    Alignment? alignment,
  }) => ElevatedButton.styleFrom(
    backgroundColor: backgroundColor,
    foregroundColor: foregroundColor,
    padding: padding,
    side: side,
    elevation: elevation,
  );
}

class TextButton extends ElevatedButton {
  const TextButton({
    super.key,
    required super.onPressed,
    super.style,
    required super.child,
  });
  const TextButton.icon({
    super.key,
    required super.onPressed,
    super.style,
    required super.icon,
    required super.label,
    super.iconAlignment,
  }) : super.icon();

  static ButtonStyle styleFrom({
    Color? backgroundColor,
    Color? foregroundColor,
    Color? disabledBackgroundColor,
    Color? disabledForegroundColor,
    Color? shadowColor,
    Color? surfaceTintColor,
    Color? overlayColor,
    Color? iconColor,
    double? iconSize,
    EdgeInsets? padding,
    BorderSide? side,
    double? elevation,
    Size? minimumSize,
    Size? fixedSize,
    Size? maximumSize,
    Object? shape,
    TextStyle? textStyle,
    VisualDensity? visualDensity,
    Object? tapTargetSize,
    Alignment? alignment,
  }) => ElevatedButton.styleFrom(
    backgroundColor: backgroundColor,
    foregroundColor: foregroundColor,
    padding: padding,
    side: side,
    elevation: elevation,
  );
}

class IconButton extends Widget {
  final void Function()? onPressed;
  final void Function()? onLongPress;
  final Widget icon;
  final Widget? selectedIcon;
  final bool? isSelected;
  final String? tooltip;
  final Color? color;
  final Color? disabledColor;
  final Color? focusColor;
  final Color? hoverColor;
  final Color? highlightColor;
  final Color? splashColor;
  final double? splashRadius;
  final double? iconSize;
  final VisualDensity? visualDensity;
  final EdgeInsets? padding;
  final Alignment? alignment;
  final BoxConstraints? constraints;
  final ButtonStyle? style;
  final FocusNode? focusNode;
  final bool autofocus;
  final bool? enableFeedback;
  final MouseCursor? mouseCursor;

  const IconButton({
    super.key,
    required this.onPressed,
    this.onLongPress,
    required this.icon,
    this.selectedIcon,
    this.isSelected,
    this.tooltip,
    this.color,
    this.disabledColor,
    this.focusColor,
    this.hoverColor,
    this.highlightColor,
    this.splashColor,
    this.splashRadius,
    this.iconSize,
    this.visualDensity,
    this.padding,
    this.alignment,
    this.constraints,
    this.style,
    this.focusNode,
    this.autofocus = false,
    this.enableFeedback,
    this.mouseCursor,
  });
}

class InkWell extends Widget {
  final void Function()? onTap;
  final void Function()? onDoubleTap;
  final void Function()? onLongPress;
  final void Function(TapDownDetails)? onTapDown;
  final void Function(Object)? onTapUp;
  final void Function()? onTapCancel;
  final void Function(bool)? onHover;
  final MouseCursor? mouseCursor;
  final Color? focusColor;
  final Color? hoverColor;
  final Color? highlightColor;
  final Object? overlayColor;
  final Color? splashColor;
  final double? radius;
  final BorderRadius? borderRadius;
  final ShapeBorder? customBorder;
  final bool? enableFeedback;
  final FocusNode? focusNode;
  final bool autofocus;
  final Widget? child;

  const InkWell({
    super.key,
    this.onTap,
    this.onDoubleTap,
    this.onLongPress,
    this.onTapDown,
    this.onTapUp,
    this.onTapCancel,
    this.onHover,
    this.mouseCursor,
    this.focusColor,
    this.hoverColor,
    this.highlightColor,
    this.overlayColor,
    this.splashColor,
    this.radius,
    this.borderRadius,
    this.customBorder,
    this.enableFeedback = true,
    this.focusNode,
    this.autofocus = false,
    this.child,
  });
}

enum FloatingLabelBehavior { never, auto, always }

enum TextCapitalization { words, sentences, characters, none }

abstract class InputBorder {
  const InputBorder();
  static const InputBorder none = _NoInputBorder();
}

class _NoInputBorder extends InputBorder {
  const _NoInputBorder();
}

class OutlineInputBorder extends InputBorder {
  final BorderRadius borderRadius;
  final BorderSide borderSide;
  const OutlineInputBorder({
    this.borderRadius = const BorderRadius.all(Radius.circular(8)),
    this.borderSide = const BorderSide(),
  });
}

class UnderlineInputBorder extends InputBorder {
  final BorderSide borderSide;
  const UnderlineInputBorder({this.borderSide = const BorderSide()});
}

class InputDecoration {
  final Widget? icon;
  final Color? iconColor;
  final Widget? label;
  final String? labelText;
  final TextStyle? labelStyle;
  final TextStyle? floatingLabelStyle;
  final FloatingLabelBehavior? floatingLabelBehavior;
  final String? helperText;
  final TextStyle? helperStyle;
  final int? helperMaxLines;
  final String? hintText;
  final TextStyle? hintStyle;
  final int? hintMaxLines;
  final String? errorText;
  final TextStyle? errorStyle;
  final int? errorMaxLines;
  final bool? isDense;
  final EdgeInsets? contentPadding;
  final bool? isCollapsed;
  final Widget? prefixIcon;
  final BoxConstraints? prefixIconConstraints;
  final Widget? prefix;
  final String? prefixText;
  final TextStyle? prefixStyle;
  final Color? prefixIconColor;
  final Widget? suffixIcon;
  final Widget? suffix;
  final String? suffixText;
  final TextStyle? suffixStyle;
  final Color? suffixIconColor;
  final BoxConstraints? suffixIconConstraints;
  final String? counterText;
  final Widget? counter;
  final TextStyle? counterStyle;
  final bool? filled;
  final Color? fillColor;
  final Color? focusColor;
  final Color? hoverColor;
  final InputBorder? errorBorder;
  final InputBorder? focusedBorder;
  final InputBorder? focusedErrorBorder;
  final InputBorder? disabledBorder;
  final InputBorder? enabledBorder;
  final InputBorder? border;
  final bool enabled;
  final bool? alignLabelWithHint;
  final BoxConstraints? constraints;

  const InputDecoration({
    this.icon,
    this.iconColor,
    this.label,
    this.labelText,
    this.labelStyle,
    this.floatingLabelStyle,
    this.floatingLabelBehavior,
    this.helperText,
    this.helperStyle,
    this.helperMaxLines,
    this.hintText,
    this.hintStyle,
    this.hintMaxLines,
    this.errorText,
    this.errorStyle,
    this.errorMaxLines,
    this.isDense,
    this.contentPadding,
    this.isCollapsed,
    this.prefixIcon,
    this.prefixIconConstraints,
    this.prefix,
    this.prefixText,
    this.prefixStyle,
    this.prefixIconColor,
    this.suffixIcon,
    this.suffix,
    this.suffixText,
    this.suffixStyle,
    this.suffixIconColor,
    this.suffixIconConstraints,
    this.counterText,
    this.counter,
    this.counterStyle,
    this.filled,
    this.fillColor,
    this.focusColor,
    this.hoverColor,
    this.errorBorder,
    this.focusedBorder,
    this.focusedErrorBorder,
    this.disabledBorder,
    this.enabledBorder,
    this.border,
    this.enabled = true,
    this.alignLabelWithHint,
    this.constraints,
  });
}

enum TextInputAction { done, go, next, search, send, newline }

class TextInputType {
  const TextInputType._();
  static const TextInputType text = TextInputType._();
  static const TextInputType multiline = TextInputType._();
  static const TextInputType number = TextInputType._();
  static const TextInputType phone = TextInputType._();
  static const TextInputType datetime = TextInputType._();
  static const TextInputType emailAddress = TextInputType._();
  static const TextInputType url = TextInputType._();
  static const TextInputType visiblePassword = TextInputType._();
}

class TextField extends Widget {
  final TextEditingController? controller;
  final FocusNode? focusNode;
  final InputDecoration? decoration;
  final TextInputType? keyboardType;
  final TextInputAction? textInputAction;
  final TextCapitalization textCapitalization;
  final TextStyle? style;
  final TextAlign textAlign;
  final bool autofocus;
  final bool readOnly;
  final bool obscureText;
  final bool autocorrect;
  final bool enableSuggestions;
  final int? maxLines;
  final int? minLines;
  final bool expands;
  final int? maxLength;
  final bool? enabled;
  final double cursorWidth;
  final double? cursorHeight;
  final Radius? cursorRadius;
  final Color? cursorColor;
  final bool? showCursor;
  final Object? inputFormatters;
  final void Function(String)? onChanged;
  final void Function(String)? onSubmitted;
  final void Function()? onTap;
  final void Function(Object)? onTapOutside;
  final void Function()? onEditingComplete;

  const TextField({
    super.key,
    this.controller,
    this.focusNode,
    this.decoration = const InputDecoration(),
    this.keyboardType,
    this.textInputAction,
    this.textCapitalization = TextCapitalization.none,
    this.style,
    this.textAlign = TextAlign.start,
    this.autofocus = false,
    this.readOnly = false,
    this.obscureText = false,
    this.autocorrect = true,
    this.enableSuggestions = true,
    this.maxLines = 1,
    this.minLines,
    this.expands = false,
    this.maxLength,
    this.enabled,
    this.cursorWidth = 2.0,
    this.cursorHeight,
    this.cursorRadius,
    this.cursorColor,
    this.showCursor,
    this.inputFormatters,
    this.onChanged,
    this.onSubmitted,
    this.onTap,
    this.onTapOutside,
    this.onEditingComplete,
  });
}

class TextFormField extends Widget {
  final TextEditingController? controller;
  final String? initialValue;
  final FocusNode? focusNode;
  final InputDecoration? decoration;
  final TextInputType? keyboardType;
  final TextInputAction? textInputAction;
  final TextCapitalization textCapitalization;
  final TextStyle? style;
  final TextAlign textAlign;
  final bool autofocus;
  final bool readOnly;
  final bool obscureText;
  final bool autocorrect;
  final bool enableSuggestions;
  final int? maxLines;
  final int? minLines;
  final bool expands;
  final int? maxLength;
  final bool? enabled;
  final double cursorWidth;
  final double? cursorHeight;
  final Radius? cursorRadius;
  final Color? cursorColor;
  final bool? showCursor;
  final Object? inputFormatters;
  final void Function(String)? onChanged;
  final void Function(String)? onFieldSubmitted;
  final void Function(String?)? onSaved;
  final void Function()? onTap;
  final void Function(Object)? onTapOutside;
  final void Function()? onEditingComplete;
  final String? Function(String?)? validator;
  final AutovalidateMode? autovalidateMode;

  const TextFormField({
    super.key,
    this.controller,
    this.initialValue,
    this.focusNode,
    this.decoration = const InputDecoration(),
    this.keyboardType,
    this.textInputAction,
    this.textCapitalization = TextCapitalization.none,
    this.style,
    this.textAlign = TextAlign.start,
    this.autofocus = false,
    this.readOnly = false,
    this.obscureText = false,
    this.autocorrect = true,
    this.enableSuggestions = true,
    this.maxLines = 1,
    this.minLines,
    this.expands = false,
    this.maxLength,
    this.enabled,
    this.cursorWidth = 2.0,
    this.cursorHeight,
    this.cursorRadius,
    this.cursorColor,
    this.showCursor,
    this.inputFormatters,
    this.onChanged,
    this.onFieldSubmitted,
    this.onSaved,
    this.onTap,
    this.onTapOutside,
    this.onEditingComplete,
    this.validator,
    this.autovalidateMode,
  });
}

class Dialog extends Widget {
  final Color? backgroundColor;
  final EdgeInsets? insetPadding;
  final Object? shape;
  final Widget? child;

  const Dialog({
    super.key,
    this.backgroundColor,
    this.insetPadding,
    this.shape,
    this.child,
  });
}

class AlertDialog extends Widget {
  final Widget? icon;
  final Widget? title;
  final Widget? content;
  final List<Widget>? actions;

  const AlertDialog({
    super.key,
    this.icon,
    this.title,
    this.content,
    this.actions,
  });
}

Future<T?> showModalBottomSheet<T>({
  required BuildContext context,
  required Widget Function(BuildContext context) builder,
  Color? backgroundColor,
  double? elevation,
  bool isScrollControlled = false,
  bool isDismissible = true,
  bool enableDrag = true,
  bool? showDragHandle,
  bool useSafeArea = false,
  Color? barrierColor,
}) async => null;

class DraggableScrollableSheet extends Widget {
  final double initialChildSize;
  final double minChildSize;
  final double maxChildSize;
  final bool expand;
  final bool snap;
  final List<double>? snapSizes;
  final Widget Function(BuildContext context, ScrollController scrollController)
  builder;
  const DraggableScrollableSheet({
    super.key,
    this.initialChildSize = 0.5,
    this.minChildSize = 0.25,
    this.maxChildSize = 1.0,
    this.expand = true,
    this.snap = false,
    this.snapSizes,
    required this.builder,
  });
}

Future<T?> showDialog<T>({
  required BuildContext context,
  required Widget Function(BuildContext context) builder,
  bool barrierDismissible = true,
}) async => null;

Future<DateTime?> showDatePicker({
  required BuildContext context,
  DateTime? initialDate,
  required DateTime firstDate,
  required DateTime lastDate,
}) async => null;

class SliderComponentShape {
  const SliderComponentShape();
}

class SliderTrackShape {
  const SliderTrackShape();
}

class RoundSliderThumbShape extends SliderComponentShape {
  final double enabledThumbRadius;
  final double? disabledThumbRadius;
  final double elevation;
  final double pressedElevation;

  const RoundSliderThumbShape({
    this.enabledThumbRadius = 10.0,
    this.disabledThumbRadius,
    this.elevation = 1.0,
    this.pressedElevation = 6.0,
  });
}

class RoundSliderOverlayShape extends SliderComponentShape {
  final double overlayRadius;
  const RoundSliderOverlayShape({this.overlayRadius = 24.0});
}

class RoundedRectSliderTrackShape extends SliderTrackShape {
  const RoundedRectSliderTrackShape();
}

class SliderThemeData {
  final double? trackHeight;
  final Color? activeTrackColor;
  final Color? inactiveTrackColor;
  final Color? thumbColor;
  final Color? overlayColor;
  final Color? activeTickMarkColor;
  final Color? inactiveTickMarkColor;
  final SliderComponentShape? thumbShape;
  final SliderComponentShape? overlayShape;
  final SliderTrackShape? trackShape;

  const SliderThemeData({
    this.trackHeight,
    this.activeTrackColor,
    this.inactiveTrackColor,
    this.thumbColor,
    this.overlayColor,
    this.activeTickMarkColor,
    this.inactiveTickMarkColor,
    this.thumbShape,
    this.overlayShape,
    this.trackShape,
  });

  SliderThemeData copyWith({
    double? trackHeight,
    Color? activeTrackColor,
    Color? inactiveTrackColor,
    Color? thumbColor,
    Color? overlayColor,
    Color? activeTickMarkColor,
    Color? inactiveTickMarkColor,
    SliderComponentShape? thumbShape,
    SliderComponentShape? overlayShape,
    SliderTrackShape? trackShape,
  }) => SliderThemeData(
    trackHeight: trackHeight ?? this.trackHeight,
    activeTrackColor: activeTrackColor ?? this.activeTrackColor,
    inactiveTrackColor: inactiveTrackColor ?? this.inactiveTrackColor,
    thumbColor: thumbColor ?? this.thumbColor,
    overlayColor: overlayColor ?? this.overlayColor,
    activeTickMarkColor: activeTickMarkColor ?? this.activeTickMarkColor,
    inactiveTickMarkColor: inactiveTickMarkColor ?? this.inactiveTickMarkColor,
    thumbShape: thumbShape ?? this.thumbShape,
    overlayShape: overlayShape ?? this.overlayShape,
    trackShape: trackShape ?? this.trackShape,
  );
}

class SliderTheme extends Widget {
  final SliderThemeData data;
  final Widget child;

  const SliderTheme({super.key, required this.data, required this.child});

  static SliderThemeData of(BuildContext context) => const SliderThemeData();
}

class Slider extends Widget {
  final double value;
  final double min;
  final double max;
  final int? divisions;
  final String? label;
  final Color? activeColor;
  final Color? inactiveColor;
  final Color? thumbColor;
  final void Function(double)? onChanged;
  final void Function(double)? onChangeStart;
  final void Function(double)? onChangeEnd;
  final String Function(double)? semanticFormatterCallback;

  const Slider({
    super.key,
    required this.value,
    this.min = 0.0,
    this.max = 1.0,
    this.divisions,
    this.label,
    this.activeColor,
    this.inactiveColor,
    this.thumbColor,
    required this.onChanged,
    this.onChangeStart,
    this.onChangeEnd,
    this.semanticFormatterCallback,
  });
}

class RangeValues {
  final double start;
  final double end;
  const RangeValues(this.start, this.end);
}

class RangeLabels {
  final String start;
  final String end;
  const RangeLabels(this.start, this.end);
}

class RangeSlider extends Widget {
  final RangeValues values;
  final double min;
  final double max;
  final int? divisions;
  final RangeLabels? labels;
  final Color? activeColor;
  final Color? inactiveColor;
  final void Function(RangeValues)? onChanged;
  final void Function(RangeValues)? onChangeStart;
  final void Function(RangeValues)? onChangeEnd;

  const RangeSlider({
    super.key,
    required this.values,
    this.min = 0.0,
    this.max = 1.0,
    this.divisions,
    this.labels,
    this.activeColor,
    this.inactiveColor,
    required this.onChanged,
    this.onChangeStart,
    this.onChangeEnd,
  });
}

class Switch extends Widget {
  final bool value;
  final Color? activeColor;
  final Color? activeTrackColor;
  final Color? inactiveThumbColor;
  final Color? inactiveTrackColor;
  final ImageProvider? activeThumbImage;
  final ImageProvider? inactiveThumbImage;
  final Object? thumbColor;
  final Object? trackColor;
  final Object? trackOutlineColor;
  final Object? thumbIcon;
  final MaterialTapTargetSize? materialTapTargetSize;
  final Color? focusColor;
  final Color? hoverColor;
  final Object? overlayColor;
  final double? splashRadius;
  final FocusNode? focusNode;
  final bool autofocus;
  final void Function(bool)? onChanged;

  const Switch({
    super.key,
    required this.value,
    this.activeColor,
    this.activeTrackColor,
    this.inactiveThumbColor,
    this.inactiveTrackColor,
    this.activeThumbImage,
    this.inactiveThumbImage,
    this.thumbColor,
    this.trackColor,
    this.trackOutlineColor,
    this.thumbIcon,
    this.materialTapTargetSize,
    this.focusColor,
    this.hoverColor,
    this.overlayColor,
    this.splashRadius,
    this.focusNode,
    this.autofocus = false,
    required this.onChanged,
  });

  const Switch.adaptive({
    super.key,
    required this.value,
    this.activeColor,
    this.activeTrackColor,
    this.inactiveThumbColor,
    this.inactiveTrackColor,
    this.activeThumbImage,
    this.inactiveThumbImage,
    this.thumbColor,
    this.trackColor,
    this.trackOutlineColor,
    this.thumbIcon,
    this.materialTapTargetSize,
    this.focusColor,
    this.hoverColor,
    this.overlayColor,
    this.splashRadius,
    this.focusNode,
    this.autofocus = false,
    required this.onChanged,
  });
}

class SwitchListTile extends Widget {
  final bool value;
  final Widget? title;
  final Widget? subtitle;
  final Widget? secondary;
  final Color? activeColor;
  final Color? activeTrackColor;
  final Color? inactiveThumbColor;
  final Color? inactiveTrackColor;
  final ImageProvider? activeThumbImage;
  final ImageProvider? inactiveThumbImage;
  final Object? thumbColor;
  final Object? trackColor;
  final Object? trackOutlineColor;
  final Object? thumbIcon;
  final Color? tileColor;
  final Color? selectedTileColor;
  final Color? hoverColor;
  final bool selected;
  final bool? dense;
  final VisualDensity? visualDensity;
  final ShapeBorder? shape;
  final ListTileControlAffinity? controlAffinity;
  final EdgeInsets? contentPadding;
  final MaterialTapTargetSize? materialTapTargetSize;
  final bool? enableFeedback;
  final void Function(bool)? onChanged;

  const SwitchListTile({
    super.key,
    required this.value,
    this.title,
    this.subtitle,
    this.secondary,
    this.activeColor,
    this.activeTrackColor,
    this.inactiveThumbColor,
    this.inactiveTrackColor,
    this.activeThumbImage,
    this.inactiveThumbImage,
    this.thumbColor,
    this.trackColor,
    this.trackOutlineColor,
    this.thumbIcon,
    this.tileColor,
    this.selectedTileColor,
    this.hoverColor,
    this.selected = false,
    this.dense,
    this.visualDensity,
    this.shape,
    this.controlAffinity,
    this.contentPadding,
    this.materialTapTargetSize,
    this.enableFeedback,
    required this.onChanged,
  });
}

class Checkbox extends Widget {
  final bool? value;
  final bool tristate;
  final Color? activeColor;
  final Object? fillColor;
  final Color? checkColor;
  final Color? focusColor;
  final Color? hoverColor;
  final Object? overlayColor;
  final double? splashRadius;
  final MaterialTapTargetSize? materialTapTargetSize;
  final VisualDensity? visualDensity;
  final FocusNode? focusNode;
  final bool autofocus;
  final ShapeBorder? shape;
  final BorderSide? side;
  final bool isError;
  final String? semanticLabel;
  final void Function(bool?)? onChanged;

  const Checkbox({
    super.key,
    required this.value,
    this.tristate = false,
    this.activeColor,
    this.fillColor,
    this.checkColor,
    this.focusColor,
    this.hoverColor,
    this.overlayColor,
    this.splashRadius,
    this.materialTapTargetSize,
    this.visualDensity,
    this.focusNode,
    this.autofocus = false,
    this.shape,
    this.side,
    this.isError = false,
    this.semanticLabel,
    required this.onChanged,
  });
}

enum ListTileControlAffinity { leading, trailing, platform }

class CheckboxListTile extends Widget {
  final bool? value;
  final bool tristate;
  final Widget? title;
  final Widget? subtitle;
  final Widget? secondary;
  final Color? activeColor;
  final Object? fillColor;
  final Color? checkColor;
  final Color? tileColor;
  final Color? selectedTileColor;
  final bool selected;
  final ShapeBorder? shape;
  final ShapeBorder? checkboxShape;
  final BorderSide? side;
  final bool isError;
  final EdgeInsets? contentPadding;
  final ListTileControlAffinity? controlAffinity;
  final bool? dense;
  final VisualDensity? visualDensity;
  final MaterialTapTargetSize? materialTapTargetSize;
  final bool? enableFeedback;
  final void Function(bool?)? onChanged;

  const CheckboxListTile({
    super.key,
    required this.value,
    this.tristate = false,
    this.title,
    this.subtitle,
    this.secondary,
    this.activeColor,
    this.fillColor,
    this.checkColor,
    this.tileColor,
    this.selectedTileColor,
    this.selected = false,
    this.shape,
    this.checkboxShape,
    this.side,
    this.isError = false,
    this.contentPadding,
    this.controlAffinity,
    this.dense,
    this.visualDensity,
    this.materialTapTargetSize,
    this.enableFeedback,
    required this.onChanged,
  });
}

class DropdownMenuItem<T> extends Widget {
  final T? value;
  final bool enabled;
  final Alignment alignment;
  final void Function()? onTap;
  final Widget child;

  const DropdownMenuItem({
    super.key,
    this.value,
    this.enabled = true,
    this.alignment = Alignment.centerLeft,
    this.onTap,
    required this.child,
  });
}

class DropdownButtonHideUnderline extends Widget {
  final Widget child;
  const DropdownButtonHideUnderline({super.key, required this.child});
}

class DropdownButton<T> extends Widget {
  final List<DropdownMenuItem<T>>? items;
  final Object? selectedItemBuilder;
  final T? value;
  final Widget? hint;
  final Widget? disabledHint;
  final void Function(T?)? onChanged;
  final void Function()? onTap;
  final int elevation;
  final TextStyle? style;
  final Widget? underline;
  final Widget? icon;
  final Color? iconDisabledColor;
  final Color? iconEnabledColor;
  final double iconSize;
  final bool isDense;
  final bool isExpanded;
  final double? itemHeight;
  final Color? focusColor;
  final FocusNode? focusNode;
  final bool autofocus;
  final Color? dropdownColor;
  final double? menuMaxHeight;
  final bool? enableFeedback;
  final Alignment alignment;
  final BorderRadius? borderRadius;
  final EdgeInsets? padding;

  const DropdownButton({
    super.key,
    required this.items,
    this.selectedItemBuilder,
    this.value,
    this.hint,
    this.disabledHint,
    required this.onChanged,
    this.onTap,
    this.elevation = 8,
    this.style,
    this.underline,
    this.icon,
    this.iconDisabledColor,
    this.iconEnabledColor,
    this.iconSize = 24.0,
    this.isDense = false,
    this.isExpanded = false,
    this.itemHeight,
    this.focusColor,
    this.focusNode,
    this.autofocus = false,
    this.dropdownColor,
    this.menuMaxHeight,
    this.enableFeedback,
    this.alignment = Alignment.centerLeft,
    this.borderRadius,
    this.padding,
  });
}

class ButtonSegment<T> {
  final T value;
  final Widget? label;
  final Widget? icon;
  final String? tooltip;
  final bool enabled;

  const ButtonSegment({
    required this.value,
    this.label,
    this.icon,
    this.tooltip,
    this.enabled = true,
  });
}

class SegmentedButton<T> extends Widget {
  final List<ButtonSegment<T>> segments;
  final Set<T> selected;
  final void Function(Set<T>)? onSelectionChanged;
  final bool multiSelectionEnabled;
  final bool emptySelectionAllowed;
  final bool showSelectedIcon;
  final ButtonStyle? style;

  const SegmentedButton({
    super.key,
    required this.segments,
    required this.selected,
    this.onSelectionChanged,
    this.multiSelectionEnabled = false,
    this.emptySelectionAllowed = false,
    this.showSelectedIcon = true,
    this.style,
  });
}

class InputDatePickerFormField extends Widget {
  final DateTime? initialDate;
  final DateTime firstDate;
  final DateTime lastDate;
  final void Function(DateTime)? onDateSubmitted;
  final void Function(DateTime)? onDateSaved;
  final String? fieldHintText;
  final String? fieldLabelText;

  const InputDatePickerFormField({
    super.key,
    this.initialDate,
    required this.firstDate,
    required this.lastDate,
    this.onDateSubmitted,
    this.onDateSaved,
    this.fieldHintText,
    this.fieldLabelText,
  });
}

enum MaterialTapTargetSize { padded, shrinkWrap }

class Chip extends Widget {
  final Widget label;
  final Widget? avatar;
  final TextStyle? labelStyle;
  final EdgeInsets? labelPadding;
  final Color? backgroundColor;
  final EdgeInsets? padding;
  final BorderSide? side;
  final Object? shape;
  final Clip clipBehavior;
  final FocusNode? focusNode;
  final bool autofocus;
  final VisualDensity? visualDensity;
  final MaterialTapTargetSize? materialTapTargetSize;
  final double? elevation;
  final Color? shadowColor;
  final Color? surfaceTintColor;
  final IconThemeData? iconTheme;
  final Widget? deleteIcon;
  final void Function()? onDeleted;
  final Color? deleteIconColor;
  final String? deleteButtonTooltipMessage;

  const Chip({
    super.key,
    required this.label,
    this.avatar,
    this.labelStyle,
    this.labelPadding,
    this.backgroundColor,
    this.padding,
    this.side,
    this.shape,
    this.clipBehavior = Clip.none,
    this.focusNode,
    this.autofocus = false,
    this.visualDensity,
    this.materialTapTargetSize,
    this.elevation,
    this.shadowColor,
    this.surfaceTintColor,
    this.iconTheme,
    this.deleteIcon,
    this.onDeleted,
    this.deleteIconColor,
    this.deleteButtonTooltipMessage,
  });
}

class ActionChip extends Widget {
  final Widget label;
  final Widget? avatar;
  final TextStyle? labelStyle;
  final EdgeInsets? labelPadding;
  final EdgeInsets? padding;
  final Color? backgroundColor;
  final Color? disabledColor;
  final double? elevation;
  final double? pressElevation;
  final BorderSide? side;
  final Object? shape;
  final Clip clipBehavior;
  final FocusNode? focusNode;
  final bool autofocus;
  final VisualDensity? visualDensity;
  final MaterialTapTargetSize? materialTapTargetSize;
  final Color? shadowColor;
  final Color? surfaceTintColor;
  final IconThemeData? iconTheme;
  final String? tooltip;
  final void Function()? onPressed;

  const ActionChip({
    super.key,
    required this.label,
    this.avatar,
    this.labelStyle,
    this.labelPadding,
    this.padding,
    this.backgroundColor,
    this.disabledColor,
    this.elevation,
    this.pressElevation,
    this.side,
    this.shape,
    this.clipBehavior = Clip.none,
    this.focusNode,
    this.autofocus = false,
    this.visualDensity,
    this.materialTapTargetSize,
    this.shadowColor,
    this.surfaceTintColor,
    this.iconTheme,
    this.tooltip,
    this.onPressed,
  });
}

class FilterChip extends Widget {
  final Widget label;
  final Widget? avatar;
  final TextStyle? labelStyle;
  final EdgeInsets? labelPadding;
  final EdgeInsets? padding;
  final bool selected;
  final Color? backgroundColor;
  final Color? disabledColor;
  final Color? selectedColor;
  final Color? checkmarkColor;
  final bool? showCheckmark;
  final double? elevation;
  final double? pressElevation;
  final BorderSide? side;
  final Object? shape;
  final Clip clipBehavior;
  final FocusNode? focusNode;
  final bool autofocus;
  final VisualDensity? visualDensity;
  final MaterialTapTargetSize? materialTapTargetSize;
  final Color? shadowColor;
  final Color? selectedShadowColor;
  final Color? surfaceTintColor;
  final IconThemeData? iconTheme;
  final String? tooltip;
  final void Function(bool)? onSelected;

  const FilterChip({
    super.key,
    required this.label,
    this.avatar,
    this.labelStyle,
    this.labelPadding,
    this.padding,
    this.selected = false,
    this.backgroundColor,
    this.disabledColor,
    this.selectedColor,
    this.checkmarkColor,
    this.showCheckmark,
    this.elevation,
    this.pressElevation,
    this.side,
    this.shape,
    this.clipBehavior = Clip.none,
    this.focusNode,
    this.autofocus = false,
    this.visualDensity,
    this.materialTapTargetSize,
    this.shadowColor,
    this.selectedShadowColor,
    this.surfaceTintColor,
    this.iconTheme,
    this.tooltip,
    required this.onSelected,
  });
}

class ChoiceChip extends Widget {
  final Widget label;
  final Widget? avatar;
  final TextStyle? labelStyle;
  final EdgeInsets? labelPadding;
  final EdgeInsets? padding;
  final bool selected;
  final Color? backgroundColor;
  final Color? disabledColor;
  final Color? selectedColor;
  final Color? checkmarkColor;
  final bool? showCheckmark;
  final double? elevation;
  final double? pressElevation;
  final BorderSide? side;
  final Object? shape;
  final Clip clipBehavior;
  final FocusNode? focusNode;
  final bool autofocus;
  final VisualDensity? visualDensity;
  final MaterialTapTargetSize? materialTapTargetSize;
  final Color? shadowColor;
  final Color? selectedShadowColor;
  final Color? surfaceTintColor;
  final IconThemeData? iconTheme;
  final String? tooltip;
  final void Function(bool)? onSelected;

  const ChoiceChip({
    super.key,
    required this.label,
    this.avatar,
    this.labelStyle,
    this.labelPadding,
    this.padding,
    required this.selected,
    this.backgroundColor,
    this.disabledColor,
    this.selectedColor,
    this.checkmarkColor,
    this.showCheckmark,
    this.elevation,
    this.pressElevation,
    this.side,
    this.shape,
    this.clipBehavior = Clip.none,
    this.focusNode,
    this.autofocus = false,
    this.visualDensity,
    this.materialTapTargetSize,
    this.shadowColor,
    this.selectedShadowColor,
    this.surfaceTintColor,
    this.iconTheme,
    this.tooltip,
    this.onSelected,
  });
}

class InputChip extends Widget {
  final Widget label;
  final Widget? avatar;
  final TextStyle? labelStyle;
  final EdgeInsets? labelPadding;
  final EdgeInsets? padding;
  final bool selected;
  final bool isEnabled;
  final Color? backgroundColor;
  final Color? disabledColor;
  final Color? selectedColor;
  final Color? checkmarkColor;
  final bool? showCheckmark;
  final double? elevation;
  final double? pressElevation;
  final BorderSide? side;
  final Object? shape;
  final Clip clipBehavior;
  final FocusNode? focusNode;
  final bool autofocus;
  final VisualDensity? visualDensity;
  final MaterialTapTargetSize? materialTapTargetSize;
  final Color? shadowColor;
  final Color? selectedShadowColor;
  final Color? surfaceTintColor;
  final IconThemeData? iconTheme;
  final String? tooltip;
  final Widget? deleteIcon;
  final void Function()? onDeleted;
  final Color? deleteIconColor;
  final String? deleteButtonTooltipMessage;
  final void Function()? onPressed;
  final void Function(bool)? onSelected;

  const InputChip({
    super.key,
    required this.label,
    this.avatar,
    this.labelStyle,
    this.labelPadding,
    this.padding,
    this.selected = false,
    this.isEnabled = true,
    this.backgroundColor,
    this.disabledColor,
    this.selectedColor,
    this.checkmarkColor,
    this.showCheckmark,
    this.elevation,
    this.pressElevation,
    this.side,
    this.shape,
    this.clipBehavior = Clip.none,
    this.focusNode,
    this.autofocus = false,
    this.visualDensity,
    this.materialTapTargetSize,
    this.shadowColor,
    this.selectedShadowColor,
    this.surfaceTintColor,
    this.iconTheme,
    this.tooltip,
    this.deleteIcon,
    this.onDeleted,
    this.deleteIconColor,
    this.deleteButtonTooltipMessage,
    this.onPressed,
    this.onSelected,
  });
}

class LinearProgressIndicator extends Widget {
  final double? value;
  final Color? backgroundColor;
  final Color? color;
  final Animation<Color?>? valueColor;
  final double? minHeight;
  final BorderRadius? borderRadius;
  final String? semanticsLabel;
  final String? semanticsValue;
  final StrokeCap? strokeCap;

  const LinearProgressIndicator({
    super.key,
    this.value,
    this.backgroundColor,
    this.color,
    this.valueColor,
    this.minHeight,
    this.borderRadius,
    this.semanticsLabel,
    this.semanticsValue,
    this.strokeCap,
  });
}

class CircularProgressIndicator extends Widget {
  final double? value;
  final double? strokeWidth;
  final double strokeAlign;
  final Color? color;
  final Animation<Color?>? valueColor;
  final Color? backgroundColor;
  final String? semanticsLabel;
  final String? semanticsValue;
  final StrokeCap? strokeCap;

  const CircularProgressIndicator({
    super.key,
    this.value,
    this.strokeWidth,
    this.strokeAlign = 0.0,
    this.color,
    this.valueColor,
    this.backgroundColor,
    this.semanticsLabel,
    this.semanticsValue,
    this.strokeCap,
  });
}

class ExpansionTile extends Widget {
  final Widget title;
  final Widget? subtitle;
  final Widget? leading;
  final Widget? trailing;
  final bool initiallyExpanded;
  final bool maintainState;
  final List<Widget> children;
  final EdgeInsets? tilePadding;
  final EdgeInsets? childrenPadding;
  final Alignment? expandedAlignment;
  final CrossAxisAlignment? expandedCrossAxisAlignment;
  final Color? backgroundColor;
  final Color? collapsedBackgroundColor;
  final Color? textColor;
  final Color? collapsedTextColor;
  final Color? iconColor;
  final Color? collapsedIconColor;
  final Object? shape;
  final Object? collapsedShape;
  final Clip? clipBehavior;
  final ListTileControlAffinity? controlAffinity;
  final Object? controller;
  final bool? dense;
  final VisualDensity? visualDensity;
  final bool? enableFeedback;
  final bool enabled;
  final void Function(bool)? onExpansionChanged;

  const ExpansionTile({
    super.key,
    required this.title,
    this.subtitle,
    this.leading,
    this.trailing,
    this.initiallyExpanded = false,
    this.maintainState = false,
    this.children = const <Widget>[],
    this.tilePadding,
    this.childrenPadding,
    this.expandedAlignment,
    this.expandedCrossAxisAlignment,
    this.backgroundColor,
    this.collapsedBackgroundColor,
    this.textColor,
    this.collapsedTextColor,
    this.iconColor,
    this.collapsedIconColor,
    this.shape,
    this.collapsedShape,
    this.clipBehavior,
    this.controlAffinity,
    this.controller,
    this.dense,
    this.visualDensity,
    this.enableFeedback = true,
    this.enabled = true,
    this.onExpansionChanged,
  });
}

class Drawer extends Widget {
  final Color? backgroundColor;
  final double? elevation;
  final double? width;
  final Object? shape;
  final String? semanticLabel;
  final Widget? child;

  const Drawer({
    super.key,
    this.backgroundColor,
    this.elevation,
    this.width,
    this.shape,
    this.semanticLabel,
    this.child,
  });
}

class Tooltip extends Widget {
  final String? message;
  final Widget? child;

  const Tooltip({super.key, this.message, this.child});
}

class DataColumn {
  final Widget label;
  final String? tooltip;
  final bool numeric;

  const DataColumn({required this.label, this.tooltip, this.numeric = false});
}

class DataCell {
  final Widget child;
  final bool placeholder;
  final bool showEditIcon;

  const DataCell(
    this.child, {
    this.placeholder = false,
    this.showEditIcon = false,
  });
}

class DataRow {
  final Key? key;
  final List<DataCell> cells;
  final bool selected;

  const DataRow({this.key, required this.cells, this.selected = false});
}

class DataTable extends Widget {
  final List<DataColumn> columns;
  final int? sortColumnIndex;
  final bool sortAscending;
  final void Function(bool?)? onSelectAll;
  final List<DataRow> rows;
  final double? columnSpacing;
  final double? horizontalMargin;
  final double? checkboxHorizontalMargin;
  final double? headingRowHeight;
  final double? dataRowMinHeight;
  final double? dataRowMaxHeight;
  final Object? headingRowColor;
  final Object? dataRowColor;
  final TextStyle? headingTextStyle;
  final TextStyle? dataTextStyle;
  final BoxDecoration? decoration;
  final TableBorder? border;
  final double? dividerThickness;
  final bool showBottomBorder;
  final bool showCheckboxColumn;
  final Clip clipBehavior;

  const DataTable({
    super.key,
    required this.columns,
    this.sortColumnIndex,
    this.sortAscending = true,
    this.onSelectAll,
    required this.rows,
    this.columnSpacing,
    this.horizontalMargin,
    this.checkboxHorizontalMargin,
    this.headingRowHeight,
    this.dataRowMinHeight,
    this.dataRowMaxHeight,
    this.headingRowColor,
    this.dataRowColor,
    this.headingTextStyle,
    this.dataTextStyle,
    this.decoration,
    this.border,
    this.dividerThickness,
    this.showBottomBorder = false,
    this.showCheckboxColumn = true,
    this.clipBehavior = Clip.none,
  });
}

class TableBorder {
  const TableBorder();
  const TableBorder.all({
    Color color = const Color(0xFF000000),
    double width = 1.0,
  });
}

enum ThemeMode { system, light, dark }

enum MaterialType { canvas, card, circle, button, transparency }

class Material extends Widget {
  final MaterialType type;
  final double elevation;
  final Color? color;
  final Color? shadowColor;
  final Color? surfaceTintColor;
  final TextStyle? textStyle;
  final BorderRadius? borderRadius;
  final ShapeBorder? shape;
  final bool borderOnForeground;
  final Clip clipBehavior;
  final Duration animationDuration;
  final Widget? child;

  const Material({
    super.key,
    this.type = MaterialType.canvas,
    this.elevation = 0.0,
    this.color,
    this.shadowColor,
    this.surfaceTintColor,
    this.textStyle,
    this.borderRadius,
    this.shape,
    this.borderOnForeground = true,
    this.clipBehavior = Clip.none,
    this.animationDuration = const Duration(milliseconds: 200),
    this.child,
  });
}

class Ink extends Widget {
  final EdgeInsets? padding;
  final Color? color;
  final BoxDecoration? decoration;
  final double? width;
  final double? height;
  final Widget? child;

  const Ink({
    super.key,
    this.padding,
    this.color,
    this.decoration,
    this.width,
    this.height,
    this.child,
  });

  const Ink.image({
    super.key,
    this.padding,
    required ImageProvider image,
    BoxFit? fit,
    Alignment alignment = Alignment.center,
    this.width,
    this.height,
    this.child,
  }) : color = null,
       decoration = null;
}

class MaterialApp extends Widget {
  final String title;
  final Widget? home;
  final ThemeData? theme;
  final ThemeData? darkTheme;
  final ThemeMode? themeMode;
  final Map<String, Widget Function(BuildContext)>? routes;
  final String? initialRoute;
  final Locale? locale;
  final bool debugShowCheckedModeBanner;

  const MaterialApp({
    super.key,
    this.title = '',
    this.home,
    this.theme,
    this.darkTheme,
    this.themeMode,
    this.routes,
    this.initialRoute,
    this.locale,
    this.debugShowCheckedModeBanner = true,
  });
}

class FloatingActionButton extends Widget {
  final void Function()? onPressed;
  final Widget? child;
  final String? tooltip;
  final Color? backgroundColor;
  final Color? foregroundColor;
  final Color? focusColor;
  final Color? hoverColor;
  final Color? splashColor;
  final Object? heroTag;
  final double? elevation;
  final double? focusElevation;
  final double? hoverElevation;
  final double? highlightElevation;
  final double? disabledElevation;
  final ShapeBorder? shape;
  final Clip clipBehavior;
  final FocusNode? focusNode;
  final bool autofocus;
  final MaterialTapTargetSize? materialTapTargetSize;
  final bool isExtended;

  const FloatingActionButton({
    super.key,
    required this.onPressed,
    this.child,
    this.tooltip,
    this.backgroundColor,
    this.foregroundColor,
    this.focusColor,
    this.hoverColor,
    this.splashColor,
    this.heroTag,
    this.elevation,
    this.focusElevation,
    this.hoverElevation,
    this.highlightElevation,
    this.disabledElevation,
    this.shape,
    this.clipBehavior = Clip.none,
    this.focusNode,
    this.autofocus = false,
    this.materialTapTargetSize,
    this.isExtended = false,
  });

  const FloatingActionButton.small({
    super.key,
    required this.onPressed,
    this.child,
    this.tooltip,
    this.backgroundColor,
    this.foregroundColor,
    this.focusColor,
    this.hoverColor,
    this.splashColor,
    this.heroTag,
    this.elevation,
    this.focusElevation,
    this.hoverElevation,
    this.highlightElevation,
    this.disabledElevation,
    this.shape,
    this.clipBehavior = Clip.none,
    this.focusNode,
    this.autofocus = false,
    this.materialTapTargetSize,
  }) : isExtended = false;

  const FloatingActionButton.large({
    super.key,
    required this.onPressed,
    this.child,
    this.tooltip,
    this.backgroundColor,
    this.foregroundColor,
    this.focusColor,
    this.hoverColor,
    this.splashColor,
    this.heroTag,
    this.elevation,
    this.focusElevation,
    this.hoverElevation,
    this.highlightElevation,
    this.disabledElevation,
    this.shape,
    this.clipBehavior = Clip.none,
    this.focusNode,
    this.autofocus = false,
    this.materialTapTargetSize,
  }) : isExtended = false;

  const FloatingActionButton.extended({
    super.key,
    required this.onPressed,
    required Widget label,
    Widget? icon,
    this.tooltip,
    this.backgroundColor,
    this.foregroundColor,
    this.focusColor,
    this.hoverColor,
    this.splashColor,
    this.heroTag,
    this.elevation,
    this.focusElevation,
    this.hoverElevation,
    this.highlightElevation,
    this.disabledElevation,
    this.shape,
    this.clipBehavior = Clip.none,
    this.focusNode,
    this.autofocus = false,
    this.materialTapTargetSize,
    this.isExtended = true,
  }) : child = label;
}

class ReorderableListView extends ListView {
  final void Function(int oldIndex, int newIndex) onReorder;
  final Widget? header;
  final Widget? footer;
  final bool buildDefaultDragHandles;

  const ReorderableListView({
    super.key,
    required super.children,
    required this.onReorder,
    super.scrollDirection,
    super.padding,
    this.header,
    this.footer,
    this.buildDefaultDragHandles = true,
    super.shrinkWrap,
    super.physics,
    super.controller,
  });

  const ReorderableListView.builder({
    super.key,
    required super.itemBuilder,
    required int super.itemCount,
    required this.onReorder,
    super.scrollDirection,
    super.padding,
    this.header,
    this.footer,
    this.buildDefaultDragHandles = true,
    super.shrinkWrap,
    super.physics,
    super.controller,
  }) : super.builder();
}

// ---------------------------------------------------------------------------
// Tabs. `dartc` lowers `DefaultTabController` + `TabBar` + `TabBarView` (or a
// `TabController` field) to Aether's `<Tabs>` / `<TabList>` / `<Tab>` /
// `<TabPanel>`.
// ---------------------------------------------------------------------------

class TabController {
  TabController({
    int initialIndex = 0,
    required int length,
    required TickerProvider vsync,
  });
  int get index => 0;
  set index(int value) {}
  int get length => 0;
  void animateTo(int value, {Duration? duration, Curve curve = Curves.ease}) {}
  void addListener(void Function() listener) {}
  void dispose() {}
}

class DefaultTabController extends Widget {
  const DefaultTabController({
    super.key,
    required int length,
    int initialIndex = 0,
    Duration? animationDuration,
    required Widget child,
  });

  static TabController of(BuildContext context) => throw UnimplementedError();
  static TabController? maybeOf(BuildContext context) => null;
}

class Tab extends Widget {
  const Tab({
    super.key,
    String? text,
    Widget? icon,
    Widget? child,
    double? height,
  });
}

class TabBar extends Widget {
  const TabBar({
    super.key,
    required List<Widget> tabs,
    TabController? controller,
    bool isScrollable = false,
    Color? indicatorColor,
    Color? labelColor,
    Color? unselectedLabelColor,
    TextStyle? labelStyle,
    void Function(int index)? onTap,
  });
  const TabBar.secondary({
    super.key,
    required List<Widget> tabs,
    TabController? controller,
    bool isScrollable = false,
    void Function(int index)? onTap,
  });
}

class TabBarView extends Widget {
  const TabBarView({
    super.key,
    required List<Widget> children,
    TabController? controller,
    ScrollPhysics? physics,
  });
}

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

  const ThemeData({
    this.brightness = Brightness.light,
    this.platform = TargetPlatform.android,
    this.colorScheme = const ColorScheme(),
    this.textTheme = const TextTheme(),
  });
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
  final IconData icon;
  final double? size;
  final Color? color;
  final String? semanticLabel;
  final TextDirection? textDirection;
  final bool? matchTextDirection;

  const Icon(
    this.icon, {
    super.key,
    this.size,
    this.color,
    this.semanticLabel,
    this.textDirection,
    this.matchTextDirection,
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

class AppBar extends Widget {
  final Widget? leading;
  final Widget? title;
  final List<Widget>? actions;
  final Color? backgroundColor;
  final Color? foregroundColor;
  final double? elevation;
  final Widget? bottom;

  const AppBar({
    super.key,
    this.leading,
    this.title,
    this.actions,
    this.backgroundColor,
    this.foregroundColor,
    this.elevation,
    this.bottom,
  });
}

class Card extends Widget {
  final Color? color;
  final double? elevation;
  final EdgeInsets? margin;
  final Clip? clipBehavior;
  final Widget? child;

  const Card({
    super.key,
    this.color,
    this.elevation,
    this.margin,
    this.clipBehavior,
    this.child,
  });
}

class Divider extends Widget {
  final double? height;
  final double? thickness;
  final Color? color;

  const Divider({super.key, this.height, this.thickness, this.color});
}

class VerticalDivider extends Widget {
  final double? width;
  final double? thickness;
  final Color? color;

  const VerticalDivider({super.key, this.width, this.thickness, this.color});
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
  final EdgeInsets? contentPadding;
  final Color? tileColor;
  final void Function()? onTap;

  const ListTile({
    super.key,
    this.leading,
    this.title,
    this.subtitle,
    this.trailing,
    this.contentPadding,
    this.tileColor,
    this.onTap,
  });
}

class ButtonStyle {
  final Object? backgroundColor;
  final Object? foregroundColor;
  final Object? padding;
  final Object? side;
  final Object? elevation;
  final VisualDensity? visualDensity;

  const ButtonStyle({
    this.backgroundColor,
    this.foregroundColor,
    this.padding,
    this.side,
    this.elevation,
    this.visualDensity,
  });
}

class ElevatedButton extends Widget {
  final void Function()? onPressed;
  final ButtonStyle? style;
  final Widget? icon;
  final Widget child;

  const ElevatedButton({
    super.key,
    required this.onPressed,
    this.style,
    required this.child,
  }) : icon = null;

  const ElevatedButton.icon({
    super.key,
    required this.onPressed,
    this.style,
    required Widget this.icon,
    required Widget label,
  }) : child = label;

  static ButtonStyle styleFrom({
    Color? backgroundColor,
    Color? foregroundColor,
    EdgeInsets? padding,
    BorderSide? side,
    double? elevation,
    Size? minimumSize,
    Size? fixedSize,
    Object? shape,
    TextStyle? textStyle,
    VisualDensity? visualDensity,
    Object? tapTargetSize,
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
  }) : super.icon();
  const FilledButton.tonalIcon({
    super.key,
    required super.onPressed,
    super.style,
    required super.icon,
    required super.label,
  }) : super.icon();

  static ButtonStyle styleFrom({
    Color? backgroundColor,
    Color? foregroundColor,
    EdgeInsets? padding,
    BorderSide? side,
    double? elevation,
    Size? minimumSize,
    Size? fixedSize,
    Object? shape,
    TextStyle? textStyle,
    VisualDensity? visualDensity,
    Object? tapTargetSize,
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
  }) : super.icon();

  static ButtonStyle styleFrom({
    Color? backgroundColor,
    Color? foregroundColor,
    EdgeInsets? padding,
    BorderSide? side,
    double? elevation,
    Size? minimumSize,
    Size? fixedSize,
    Object? shape,
    TextStyle? textStyle,
    VisualDensity? visualDensity,
    Object? tapTargetSize,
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
  }) : super.icon();

  static ButtonStyle styleFrom({
    Color? backgroundColor,
    Color? foregroundColor,
    EdgeInsets? padding,
    BorderSide? side,
    double? elevation,
    Size? minimumSize,
    Size? fixedSize,
    Object? shape,
    TextStyle? textStyle,
    VisualDensity? visualDensity,
    Object? tapTargetSize,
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
  final Widget icon;
  final String? tooltip;
  final Color? color;
  final double? iconSize;
  final VisualDensity? visualDensity;
  final EdgeInsets? padding;
  final ButtonStyle? style;

  const IconButton({
    super.key,
    required this.onPressed,
    required this.icon,
    this.tooltip,
    this.color,
    this.iconSize,
    this.visualDensity,
    this.padding,
    this.style,
  });
}

class InkWell extends Widget {
  final void Function()? onTap;
  final void Function()? onDoubleTap;
  final void Function()? onLongPress;
  final BorderRadius? borderRadius;
  final Widget? child;

  const InkWell({
    super.key,
    this.onTap,
    this.onDoubleTap,
    this.onLongPress,
    this.borderRadius,
    this.child,
  });
}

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
  final String? hintText;
  final String? labelText;
  final String? helperText;
  final String? errorText;
  final Widget? prefixIcon;
  final Widget? suffixIcon;
  final bool? filled;
  final Color? fillColor;
  final EdgeInsets? contentPadding;
  final InputBorder? border;
  final bool? isDense;

  const InputDecoration({
    this.hintText,
    this.labelText,
    this.helperText,
    this.errorText,
    this.prefixIcon,
    this.suffixIcon,
    this.filled,
    this.fillColor,
    this.contentPadding,
    this.border,
    this.isDense,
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
  final TextStyle? style;
  final TextAlign textAlign;
  final bool autofocus;
  final bool readOnly;
  final bool obscureText;
  final int? maxLines;
  final int? minLines;
  final int? maxLength;
  final bool? enabled;
  final void Function(String)? onChanged;
  final void Function(String)? onSubmitted;
  final void Function()? onTap;
  final void Function()? onEditingComplete;

  const TextField({
    super.key,
    this.controller,
    this.focusNode,
    this.decoration = const InputDecoration(),
    this.keyboardType,
    this.textInputAction,
    this.style,
    this.textAlign = TextAlign.start,
    this.autofocus = false,
    this.readOnly = false,
    this.obscureText = false,
    this.maxLines = 1,
    this.minLines,
    this.maxLength,
    this.enabled,
    this.onChanged,
    this.onSubmitted,
    this.onTap,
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
  final TextStyle? style;
  final TextAlign textAlign;
  final bool autofocus;
  final bool readOnly;
  final bool obscureText;
  final int? maxLines;
  final int? minLines;
  final int? maxLength;
  final bool? enabled;
  final void Function(String)? onChanged;
  final void Function(String)? onFieldSubmitted;
  final void Function(String?)? onSaved;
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
    this.style,
    this.textAlign = TextAlign.start,
    this.autofocus = false,
    this.readOnly = false,
    this.obscureText = false,
    this.maxLines = 1,
    this.minLines,
    this.maxLength,
    this.enabled,
    this.onChanged,
    this.onFieldSubmitted,
    this.onSaved,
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

class Slider extends Widget {
  final double value;
  final double min;
  final double max;
  final int? divisions;
  final String? label;
  final Color? activeColor;
  final Color? inactiveColor;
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
    required this.onChanged,
    this.onChangeStart,
    this.onChangeEnd,
    this.semanticFormatterCallback,
  });
}

class Switch extends Widget {
  final bool value;
  final Color? activeColor;
  final Color? activeTrackColor;
  final void Function(bool)? onChanged;

  const Switch({
    super.key,
    required this.value,
    this.activeColor,
    this.activeTrackColor,
    required this.onChanged,
  });
}

class SwitchListTile extends Widget {
  final bool value;
  final Widget? title;
  final Widget? subtitle;
  final Widget? secondary;
  final EdgeInsets? contentPadding;
  final void Function(bool)? onChanged;

  const SwitchListTile({
    super.key,
    required this.value,
    this.title,
    this.subtitle,
    this.secondary,
    this.contentPadding,
    required this.onChanged,
  });
}

class Checkbox extends Widget {
  final bool? value;
  final bool tristate;
  final Color? activeColor;
  final Color? checkColor;
  final String? semanticLabel;
  final void Function(bool?)? onChanged;

  const Checkbox({
    super.key,
    required this.value,
    this.tristate = false,
    this.activeColor,
    this.checkColor,
    this.semanticLabel,
    required this.onChanged,
  });
}

enum ListTileControlAffinity { leading, trailing, platform }

class CheckboxListTile extends Widget {
  final bool? value;
  final Widget? title;
  final Widget? subtitle;
  final Widget? secondary;
  final EdgeInsets? contentPadding;
  final ListTileControlAffinity? controlAffinity;
  final bool? dense;
  final void Function(bool?)? onChanged;

  const CheckboxListTile({
    super.key,
    required this.value,
    this.title,
    this.subtitle,
    this.secondary,
    this.contentPadding,
    this.controlAffinity,
    this.dense,
    required this.onChanged,
  });
}

class DropdownMenuItem<T> extends Widget {
  final T? value;
  final Widget child;

  const DropdownMenuItem({super.key, this.value, required this.child});
}

class DropdownButton<T> extends Widget {
  final List<DropdownMenuItem<T>>? items;
  final T? value;
  final Widget? hint;
  final void Function(T?)? onChanged;
  final bool isExpanded;
  final Widget? underline;
  final TextStyle? style;

  const DropdownButton({
    super.key,
    required this.items,
    this.value,
    this.hint,
    required this.onChanged,
    this.isExpanded = false,
    this.underline,
    this.style,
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

class Chip extends Widget {
  final Widget label;
  final Widget? avatar;
  final TextStyle? labelStyle;
  final Color? backgroundColor;
  final EdgeInsets? padding;
  final BorderSide? side;
  final Object? shape;
  final VisualDensity? visualDensity;
  final void Function()? onDeleted;

  const Chip({
    super.key,
    required this.label,
    this.avatar,
    this.labelStyle,
    this.backgroundColor,
    this.padding,
    this.side,
    this.shape,
    this.visualDensity,
    this.onDeleted,
  });
}

class ActionChip extends Widget {
  final Widget label;
  final Widget? avatar;
  final Color? backgroundColor;
  final BorderSide? side;
  final VisualDensity? visualDensity;
  final void Function()? onPressed;

  const ActionChip({
    super.key,
    required this.label,
    this.avatar,
    this.backgroundColor,
    this.side,
    this.visualDensity,
    this.onPressed,
  });
}

class FilterChip extends Widget {
  final Widget label;
  final bool selected;
  final Color? backgroundColor;
  final Color? selectedColor;
  final BorderSide? side;
  final VisualDensity? visualDensity;
  final void Function(bool)? onSelected;

  const FilterChip({
    super.key,
    required this.label,
    this.selected = false,
    this.backgroundColor,
    this.selectedColor,
    this.side,
    this.visualDensity,
    required this.onSelected,
  });
}

class ChoiceChip extends Widget {
  final Widget label;
  final bool selected;
  final Color? backgroundColor;
  final Color? selectedColor;
  final BorderSide? side;
  final VisualDensity? visualDensity;
  final bool? showCheckmark;
  final void Function(bool)? onSelected;

  const ChoiceChip({
    super.key,
    required this.label,
    required this.selected,
    this.backgroundColor,
    this.selectedColor,
    this.side,
    this.visualDensity,
    this.showCheckmark,
    this.onSelected,
  });
}

class LinearProgressIndicator extends Widget {
  final double? value;
  final Color? backgroundColor;
  final Color? color;
  final double? minHeight;
  final BorderRadius? borderRadius;
  final String? semanticsLabel;
  final String? semanticsValue;

  const LinearProgressIndicator({
    super.key,
    this.value,
    this.backgroundColor,
    this.color,
    this.minHeight,
    this.borderRadius,
    this.semanticsLabel,
    this.semanticsValue,
  });
}

class CircularProgressIndicator extends Widget {
  final double? value;
  final double? strokeWidth;
  final Color? color;
  final Color? backgroundColor;
  final String? semanticsLabel;
  final String? semanticsValue;

  const CircularProgressIndicator({
    super.key,
    this.value,
    this.strokeWidth,
    this.color,
    this.backgroundColor,
    this.semanticsLabel,
    this.semanticsValue,
  });
}

class ExpansionTile extends Widget {
  final Widget title;
  final Widget? subtitle;
  final Widget? leading;
  final Widget? trailing;
  final bool initiallyExpanded;
  final List<Widget> children;
  final EdgeInsets? tilePadding;
  final EdgeInsets? childrenPadding;
  final Color? backgroundColor;
  final Color? collapsedBackgroundColor;
  final Object? shape;
  final Object? collapsedShape;
  final void Function(bool)? onExpansionChanged;

  const ExpansionTile({
    super.key,
    required this.title,
    this.subtitle,
    this.leading,
    this.trailing,
    this.initiallyExpanded = false,
    this.children = const <Widget>[],
    this.tilePadding,
    this.childrenPadding,
    this.backgroundColor,
    this.collapsedBackgroundColor,
    this.shape,
    this.collapsedShape,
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
  final List<DataRow> rows;
  final double? columnSpacing;
  final double? headingRowHeight;
  final double? dataRowMinHeight;
  final double? dataRowMaxHeight;
  final TextStyle? headingTextStyle;
  final TextStyle? dataTextStyle;
  final BoxDecoration? decoration;
  final TableBorder? border;
  final bool showBottomBorder;

  const DataTable({
    super.key,
    required this.columns,
    required this.rows,
    this.columnSpacing,
    this.headingRowHeight,
    this.dataRowMinHeight,
    this.dataRowMaxHeight,
    this.headingTextStyle,
    this.dataTextStyle,
    this.decoration,
    this.border,
    this.showBottomBorder = false,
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

  const FloatingActionButton({
    super.key,
    required this.onPressed,
    this.child,
    this.tooltip,
    this.backgroundColor,
    this.foregroundColor,
  });

  const FloatingActionButton.small({
    super.key,
    required this.onPressed,
    this.child,
    this.tooltip,
    this.backgroundColor,
    this.foregroundColor,
  });

  const FloatingActionButton.large({
    super.key,
    required this.onPressed,
    this.child,
    this.tooltip,
    this.backgroundColor,
    this.foregroundColor,
  });

  const FloatingActionButton.extended({
    super.key,
    required this.onPressed,
    required Widget label,
    Widget? icon,
    this.tooltip,
    this.backgroundColor,
    this.foregroundColor,
  }) : child = label;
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

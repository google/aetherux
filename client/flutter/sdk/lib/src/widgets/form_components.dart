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

import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../ffi/upb_node.g.dart';
import '../ffi/upb_tree.dart';
import '../protocol/client_protocol.dart';
import '../state/state_write_gate.dart';
import 'node_style.dart';
import 'ui_viewport_canvas.dart';

/// One file selected via an `<input type="file">` control.
final class PickedFile {
  /// Creates a picked file descriptor.
  const PickedFile({
    required this.uri,
    required this.name,
    this.mimeType = '',
    this.sizeBytes = 0,
  });

  /// Platform URI or path of the selected file.
  final String uri;

  /// Display filename shown in the file input status text.
  final String name;

  /// Optional MIME type reported by the host file picker.
  final String mimeType;

  /// File size in bytes when known.
  final int sizeBytes;
}

/// Host adapter invoked when the user taps an `<input type="file">` control on
/// a trusted route.
typedef FilePickerAdapter = Future<List<PickedFile>> Function({
  required List<String> mimeTypes,
  required bool allowMultiple,
});

/// Resolved keyboard, autofill, and behavior settings for a text `INPUT`.
final class InputConfig {
  /// Creates a resolved input configuration.
  const InputConfig({
    required this.inputType,
    required this.inputMode,
    required this.enterKeyHint,
    required this.keyboardType,
    required this.textInputAction,
    required this.textCapitalization,
    required this.autofillHints,
    required this.autocorrect,
    required this.enableSuggestions,
    required this.suppressKeyboard,
    required this.isPickerKind,
  });

  /// Declared `UINode.input_type`.
  final InputType inputType;

  /// Declared `UINode.input_mode`.
  final InputMode inputMode;

  /// Declared `UINode.enter_key_hint`.
  final EnterKeyHint enterKeyHint;

  /// Resolved Flutter [TextInputType].
  final TextInputType keyboardType;

  /// Resolved Flutter [TextInputAction].
  final TextInputAction textInputAction;

  /// Resolved Flutter [TextCapitalization].
  final TextCapitalization textCapitalization;

  /// Resolved autofill hints (`null` when unset or `"off"`).
  final List<String>? autofillHints;

  /// Whether automatic correction is enabled.
  final bool autocorrect;

  /// Whether predictive / spell-check suggestions are enabled.
  final bool enableSuggestions;

  /// Whether `inputMode="none"` suppresses the software keyboard.
  final bool suppressKeyboard;

  /// Whether this input opens a specialized picker (`date`, `time`, `dateTime`,
  /// `color`, or `file`).
  final bool isPickerKind;

  /// Whether characters should be obscured (`inputType == password`).
  bool get obscureText => inputType == InputType.password;
}

/// Resolves [InputConfig] from a `UINode` in [viewportPtr].
InputConfig resolveAetherInputConfig(int viewportPtr, UpbNode node) {
  final inputType =
      InputType.fromValue(node.inputType(viewportPtr)) ?? InputType.unspecified;
  final inputMode =
      InputMode.fromValue(node.inputMode(viewportPtr)) ?? InputMode.unspecified;
  final enterHint =
      EnterKeyHint.fromValue(node.enterKeyHint(viewportPtr)) ??
      EnterKeyHint.unspecified;
  final capEnum =
      AetherTextCapitalization.fromValue(
        node.textCapitalization(viewportPtr),
      ) ??
      AetherTextCapitalization.unspecified;
  final multiline = node.inputMultiline(viewportPtr);

  final isPickerKind = switch (inputType) {
    InputType.date ||
    InputType.time ||
    InputType.dateTime ||
    InputType.color ||
    InputType.file => true,
    InputType.unspecified ||
    InputType.text ||
    InputType.password ||
    InputType.email ||
    InputType.number ||
    InputType.phone ||
    InputType.url ||
    InputType.search => false,
  };

  final baseKeyboard = switch (inputType) {
    InputType.number => const TextInputType.numberWithOptions(
      decimal: true,
      signed: true,
    ),
    InputType.email => TextInputType.emailAddress,
    InputType.phone => TextInputType.phone,
    InputType.url => TextInputType.url,
    InputType.date ||
    InputType.time ||
    InputType.dateTime => TextInputType.datetime,
    InputType.search ||
    InputType.password ||
    InputType.color ||
    InputType.file ||
    InputType.text ||
    InputType.unspecified =>
      multiline ? TextInputType.multiline : TextInputType.text,
  };

  var suppressKeyboard = false;
  final keyboardType = switch (inputMode) {
    InputMode.noneVariant => () {
      suppressKeyboard = true;
      return TextInputType.none;
    }(),
    InputMode.text => multiline ? TextInputType.multiline : TextInputType.text,
    InputMode.decimal => const TextInputType.numberWithOptions(
      decimal: true,
      signed: true,
    ),
    InputMode.numeric => TextInputType.number,
    InputMode.tel => TextInputType.phone,
    InputMode.search => TextInputType.text,
    InputMode.email => TextInputType.emailAddress,
    InputMode.url => TextInputType.url,
    InputMode.unspecified => baseKeyboard,
  };

  final textInputAction = switch (enterHint) {
    EnterKeyHint.enter =>
      multiline ? TextInputAction.newline : TextInputAction.done,
    EnterKeyHint.done => TextInputAction.done,
    EnterKeyHint.go => TextInputAction.go,
    EnterKeyHint.next => TextInputAction.next,
    EnterKeyHint.previous => TextInputAction.previous,
    EnterKeyHint.search => TextInputAction.search,
    EnterKeyHint.send => TextInputAction.send,
    EnterKeyHint.unspecified =>
      (inputType == InputType.search || inputMode == InputMode.search)
          ? TextInputAction.search
          : (multiline ? TextInputAction.newline : TextInputAction.done),
  };

  final textCapitalization = switch (capEnum) {
    AetherTextCapitalization.noneVariant => TextCapitalization.none,
    AetherTextCapitalization.sentences => TextCapitalization.sentences,
    AetherTextCapitalization.words => TextCapitalization.words,
    AetherTextCapitalization.characters => TextCapitalization.characters,
    AetherTextCapitalization.unspecified => TextCapitalization.none,
  };

  final hints = resolveAetherAutofillHints(node.autofillHint(viewportPtr));
  final isSensitiveOrCode =
      inputType == InputType.password ||
      inputType == InputType.email ||
      inputType == InputType.url;
  final autocorrect = node.hasAutoCorrect(viewportPtr)
      ? node.autoCorrect(viewportPtr)
      : !isSensitiveOrCode;
  final enableSuggestions = node.hasSpellCheck(viewportPtr)
      ? node.spellCheck(viewportPtr)
      : (inputType != InputType.password);

  return InputConfig(
    inputType: inputType,
    inputMode: inputMode,
    enterKeyHint: enterHint,
    keyboardType: keyboardType,
    textInputAction: textInputAction,
    textCapitalization: textCapitalization,
    autofillHints: hints,
    autocorrect: autocorrect,
    enableSuggestions: enableSuggestions,
    suppressKeyboard: suppressKeyboard,
    isPickerKind: isPickerKind,
  );
}

/// Maps HTML `autocomplete` / `UINode.autofill_hint` tokens to Flutter
/// [AutofillHints].
List<String>? resolveAetherAutofillHints(String rawHint) {
  final trimmed = rawHint.trim();
  if (trimmed.isEmpty) {
    return null;
  }
  final tokens = trimmed.split(RegExp(r'\s+'));
  final mapped = <String>[];
  for (final raw in tokens) {
    final lower = raw.toLowerCase();
    if (lower == 'off' || lower == 'false') {
      return null;
    }
    if (lower == 'on' ||
        lower == 'shipping' ||
        lower == 'billing' ||
        lower.startsWith('section-')) {
      continue;
    }
    final hint = switch (lower) {
      'username' => AutofillHints.username,
      'email' => AutofillHints.email,
      'current-password' || 'password' => AutofillHints.password,
      'new-password' => AutofillHints.newPassword,
      'one-time-code' => AutofillHints.oneTimeCode,
      'name' => AutofillHints.name,
      'given-name' => AutofillHints.givenName,
      'additional-name' => AutofillHints.middleName,
      'family-name' => AutofillHints.familyName,
      'honorific-prefix' => AutofillHints.namePrefix,
      'honorific-suffix' => AutofillHints.nameSuffix,
      'nickname' => AutofillHints.nickname,
      'organization' => AutofillHints.organizationName,
      'organization-title' => AutofillHints.jobTitle,
      'tel' => AutofillHints.telephoneNumber,
      'tel-country-code' => AutofillHints.telephoneNumberCountryCode,
      'tel-national' => AutofillHints.telephoneNumberNational,
      'street-address' => AutofillHints.fullStreetAddress,
      'address-line1' => AutofillHints.streetAddressLine1,
      'address-line2' => AutofillHints.streetAddressLine2,
      'address-line3' => AutofillHints.streetAddressLine3,
      'address-level1' => AutofillHints.addressState,
      'address-level2' => AutofillHints.addressCity,
      'postal-code' => AutofillHints.postalCode,
      'country' || 'country-name' => AutofillHints.countryName,
      'cc-name' => AutofillHints.creditCardName,
      'cc-given-name' => AutofillHints.creditCardGivenName,
      'cc-family-name' => AutofillHints.creditCardFamilyName,
      'cc-number' => AutofillHints.creditCardNumber,
      'cc-exp' => AutofillHints.creditCardExpirationDate,
      'cc-exp-month' => AutofillHints.creditCardExpirationMonth,
      'cc-exp-year' => AutofillHints.creditCardExpirationYear,
      'cc-csc' => AutofillHints.creditCardSecurityCode,
      'cc-type' => AutofillHints.creditCardType,
      'bday' => AutofillHints.birthday,
      'bday-day' => AutofillHints.birthdayDay,
      'bday-month' => AutofillHints.birthdayMonth,
      'bday-year' => AutofillHints.birthdayYear,
      'sex' => AutofillHints.gender,
      'url' => AutofillHints.url,
      _ => raw,
    };
    if (!mapped.contains(hint)) {
      mapped.add(hint);
    }
  }
  return mapped.isEmpty ? null : List<String>.unmodifiable(mapped);
}

/// Computes field width in dp from `columns * zeroGlyphWidthDp + horizontalPaddingDp`,
/// matching Android's `columnFieldWidthDp`.
double? aetherColumnFieldWidthDp({
  required int columns,
  required double zeroGlyphWidthDp,
  required double horizontalPaddingDp,
}) {
  if (columns <= 0 || zeroGlyphWidthDp <= 0) {
    return null;
  }
  return columns * zeroGlyphWidthDp + math.max(0.0, horizontalPaddingDp);
}

/// Resolves `UINode.visible_column_count` (`<textarea cols>` / `<input size>`)
/// when [node] carries no explicit CSS width.
double? resolveAetherVisibleColumnWidthDp({
  required int viewportPtr,
  required UpbNode node,
  required int renderFlags,
  required TextStyle textStyle,
  required TextDirection textDirection,
  required double horizontalPaddingDp,
}) {
  final columns = node.visibleColumnCount(viewportPtr);
  if (columns <= 0) {
    return null;
  }
  if (node.hasLayoutStyleWidthDp(viewportPtr) ||
      node.hasLayoutStyleWidthPercentage(viewportPtr) ||
      node.layoutStyleWidthTokenKey(viewportPtr).isNotEmpty ||
      node.layoutStyleFlexGrow(viewportPtr) > 0) {
    return null;
  }
  final painter = TextPainter(
    text: TextSpan(text: '0', style: textStyle),
    textDirection: textDirection,
    maxLines: 1,
  )..layout();
  final zeroW = painter.width > 0
      ? painter.width
      : (textStyle.fontSize ?? 14.0) * 0.6;
  painter.dispose();
  return aetherColumnFieldWidthDp(
    columns: columns,
    zeroGlyphWidthDp: zeroW,
    horizontalPaddingDp: horizontalPaddingDp,
  );
}

/// Collects suggestion values from the `<datalist>` identified by
/// `node.datalistId(vp)`, matching Android's `datalistOptionValues`.
List<String> aetherDatalistOptionValues(UpbTree tree, UpbNode node) {
  final vp = tree.viewportPtr;
  if (vp == 0 || !tree.isValid(node)) {
    return const <String>[];
  }
  final id = node.datalistId(vp);
  if (id.isEmpty) {
    return const <String>[];
  }
  final listNode = tree.findById(id);
  if (!tree.isValid(listNode)) {
    return const <String>[];
  }
  final out = <String>[];
  final seen = <String>{};
  void push(String raw) {
    final trimmed = raw.trim();
    if (trimmed.isNotEmpty && seen.add(trimmed)) {
      out.add(trimmed);
    }
  }

  final optCount = listNode.selectOptionsCount(vp);
  for (var i = 0; i < optCount; i++) {
    final val = listNode.selectOptionsValue(vp, i);
    push(val.isNotEmpty ? val : listNode.selectOptionsLabel(vp, i));
  }
  final childCount = tree.childCount(listNode);
  for (var i = 0; i < childCount; i++) {
    final child = tree.childAt(listNode, i);
    final val = child.textValue(vp);
    if (val.isNotEmpty) {
      push(val);
    } else if (tree.childCount(child) > 0) {
      push(tree.childAt(child, 0).textValue(vp));
    }
  }
  return out;
}

/// Filters `<datalist>` [options] against [typed] using case-insensitive
/// substring matching, collapsing to empty once [typed] equals the sole match.
List<String> aetherDatalistSuggestions(List<String> options, String typed) {
  if (options.isEmpty) {
    return const <String>[];
  }
  final query = typed.toLowerCase();
  final matches = <String>[];
  final seen = <String>{};
  for (final opt in options) {
    if (opt.isEmpty) {
      continue;
    }
    if ((query.isEmpty || opt.toLowerCase().contains(query)) && seen.add(opt)) {
      matches.add(opt);
    }
  }
  if (matches.length == 1 && matches.first == typed) {
    return const <String>[];
  }
  return matches;
}

/// Returns `true` when `UINode.content_editable` enables inline editing
/// (`"true"` or `"plaintext-only"`).
bool isAetherContentEditable(String raw) {
  final normalized = raw.trim().toLowerCase();
  return normalized == 'true' || normalized == 'plaintext-only';
}

const Map<String, String> _extensionMimeMap = <String, String>{
  'png': 'image/png',
  'jpg': 'image/jpeg',
  'jpeg': 'image/jpeg',
  'gif': 'image/gif',
  'webp': 'image/webp',
  'svg': 'image/svg+xml',
  'heic': 'image/heic',
  'avif': 'image/avif',
  'pdf': 'application/pdf',
  'txt': 'text/plain',
  'csv': 'text/csv',
  'html': 'text/html',
  'htm': 'text/html',
  'json': 'application/json',
  'xml': 'application/xml',
  'zip': 'application/zip',
  'mp4': 'video/mp4',
  'webm': 'video/webm',
  'mov': 'video/quicktime',
  'mp3': 'audio/mpeg',
  'wav': 'audio/wav',
  'ogg': 'audio/ogg',
  'm4a': 'audio/mp4',
  'doc': 'application/msword',
  'docx':
      'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
  'xls': 'application/vnd.ms-excel',
  'xlsx': 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
};

/// Normalizes HTML `<input type="file" accept="...">` entries (`image/*`,
/// `application/pdf`, `.csv`) into platform MIME filters (`*/*` when empty or
/// unrecognized), matching Android's `acceptedMediaTypesToMimeTypes`.
List<String> aetherAcceptedMediaTypesToMimeTypes(Iterable<String> accepted) {
  final mimes = <String>[];
  final seen = <String>{};
  for (final entry in accepted) {
    for (final part in entry.split(',')) {
      final token = part.trim().toLowerCase();
      if (token.isEmpty) {
        continue;
      }
      String? resolved;
      if (token.contains('/')) {
        resolved = token;
      } else if (token.startsWith('.')) {
        resolved = _extensionMimeMap[token.substring(1)];
      } else {
        resolved = _extensionMimeMap[token];
      }
      if (resolved != null && seen.add(resolved)) {
        mimes.add(resolved);
      }
    }
  }
  return mimes.isEmpty ? const <String>['*/*'] : mimes;
}

/// Reads `UINode.accepted_media_types` for [node] and converts them to MIME
/// filter strings.
List<String> readAetherAcceptedMimeTypes(int viewportPtr, UpbNode node) {
  final count = node.acceptedMediaTypesCount(viewportPtr);
  if (count <= 0) {
    return const <String>['*/*'];
  }
  final raw = <String>[
    for (var i = 0; i < count; i++) node.acceptedMediaTypes(viewportPtr, i),
  ];
  return aetherAcceptedMediaTypesToMimeTypes(raw);
}

/// Resolves the effective `FormEncType` wire enum (`FormEncType`) for a
/// form submission triggered by [submitterNode] (`<button formEncType>` wins
/// over enclosing `<form encType>`).
int resolveAetherEffectiveFormEncType(UpbTree tree, UpbNode submitterNode) {
  final vp = tree.viewportPtr;
  if (vp == 0 || !tree.isValid(submitterNode)) {
    return 0;
  }
  final own = submitterNode.formEncType(vp);
  if (own != FormEncType.unspecified.wireValue) {
    return own;
  }
  final explicitFormId = submitterNode.formId(vp);
  if (explicitFormId.isNotEmpty) {
    final targetForm = tree.findById(explicitFormId);
    if (tree.isValid(targetForm)) {
      final formEnc = targetForm.formEncType(vp);
      if (formEnc != FormEncType.unspecified.wireValue) {
        return formEnc;
      }
    }
  }
  var cur = tree.parentOf(submitterNode);
  while (tree.isValid(cur)) {
    if (SemanticTag.fromValue(cur.semanticTag(vp)) == SemanticTag.form) {
      final formEnc = cur.formEncType(vp);
      if (formEnc != FormEncType.unspecified.wireValue) {
        return formEnc;
      }
      break;
    }
    cur = tree.parentOf(cur);
  }
  return 0;
}

/// Resolves the owning form ID (`explicit form_id`, nearest `<form id>`, or
/// `'default'`) for [node].
String resolveAetherOwningFormId(UpbTree tree, UpbNode node) {
  final vp = tree.viewportPtr;
  if (vp == 0 || !tree.isValid(node)) {
    return 'default';
  }
  final explicit = node.formId(vp);
  if (explicit.isNotEmpty) {
    return explicit;
  }
  var cur = node;
  while (tree.isValid(cur)) {
    if (SemanticTag.fromValue(cur.semanticTag(vp)) == SemanticTag.form) {
      final id = cur.id(vp);
      return id.isNotEmpty ? id : 'default';
    }
    cur = tree.parentOf(cur);
  }
  return 'default';
}

/// Decoded `ValidationRule` entry on a `UINode`.
final class ValidationRuleSpec {
  /// Creates a decoded validation rule.
  const ValidationRuleSpec({
    required this.ruleType,
    required this.errorMessage,
    required this.pattern,
    this.celCondition,
  });

  /// Rule kind (`required`, `pattern`, `min`, `max`, `minlength`, `maxlength`,
  /// `email`, `url`, `custom`).
  final String ruleType;

  /// Author-supplied error message when validation fails.
  final String errorMessage;

  /// Regular expression or bound literal in `ValidationRule.pattern`.
  final String pattern;

  /// Optional CEL boolean expression (`ValidationRule.cel_condition`).
  final ClientExpr? celCondition;
}

/// Reads all `UINode.validation_rules` on [node], decoding optional
/// `cel_condition` (`Expr` field 3 inside `UINode` repeated field 70).
List<ValidationRuleSpec> readAetherValidationRules(UpbTree tree, UpbNode node) {
  final vp = tree.viewportPtr;
  if (vp == 0 || !tree.isValid(node)) {
    return const <ValidationRuleSpec>[];
  }
  final count = node.validationRulesCount(vp);
  if (count <= 0) {
    return const <ValidationRuleSpec>[];
  }
  final celExprs = _decodeValidationCelConditions(tree.nodeProtoBytes(node));
  return List<ValidationRuleSpec>.generate(count, (i) {
    return ValidationRuleSpec(
      ruleType: node.validationRulesRuleType(vp, i),
      errorMessage: node.validationRulesErrorMessage(vp, i),
      pattern: node.validationRulesPattern(vp, i),
      celCondition: i < celExprs.length ? celExprs[i] : null,
    );
  }, growable: false);
}

List<ClientExpr?> _decodeValidationCelConditions(Uint8List? nodeProto) {
  if (nodeProto == null || nodeProto.isEmpty) {
    return const <ClientExpr?>[];
  }
  final out = <ClientExpr?>[];
  var offset = 0;
  while (offset < nodeProto.length) {
    final (tag, nextOff) = _readVarint(nodeProto, offset);
    if (nextOff < 0) {
      break;
    }
    offset = nextOff;
    final fieldNumber = tag >>> 3;
    final wireType = tag & 0x7;
    if (wireType == 2) {
      final (len, bodyOff) = _readVarint(nodeProto, offset);
      if (bodyOff < 0 || bodyOff + len > nodeProto.length) {
        break;
      }
      if (fieldNumber == 70) {
        final ruleSlice = Uint8List.sublistView(
          nodeProto,
          bodyOff,
          bodyOff + len,
        );
        out.add(_extractRuleCelExpr(ruleSlice));
      }
      offset = bodyOff + len;
    } else {
      offset = _skipWireField(nodeProto, offset, wireType);
      if (offset < 0) {
        break;
      }
    }
  }
  return out;
}

ClientExpr? _extractRuleCelExpr(Uint8List ruleBytes) {
  var offset = 0;
  Uint8List? exprProto;
  while (offset < ruleBytes.length) {
    final (tag, nextOff) = _readVarint(ruleBytes, offset);
    if (nextOff < 0) {
      break;
    }
    offset = nextOff;
    final fieldNumber = tag >>> 3;
    final wireType = tag & 0x7;
    if (wireType == 2) {
      final (len, bodyOff) = _readVarint(ruleBytes, offset);
      if (bodyOff < 0 || bodyOff + len > ruleBytes.length) {
        break;
      }
      if (fieldNumber == 3 && len > 0) {
        exprProto = Uint8List.fromList(
          Uint8List.sublistView(ruleBytes, bodyOff, bodyOff + len),
        );
      }
      offset = bodyOff + len;
    } else {
      offset = _skipWireField(ruleBytes, offset, wireType);
      if (offset < 0) {
        break;
      }
    }
  }
  if (exprProto == null) {
    return null;
  }
  final cursorBytes = protoBytesToCursor(ProtoCursorKind.expr, exprProto);
  if (cursorBytes == null || cursorBytes.isEmpty) {
    return null;
  }
  return ClientExpr.read(UpbBinaryCursor(cursorBytes));
}

(int, int) _readVarint(Uint8List bytes, int start) {
  var result = 0;
  var shift = 0;
  var i = start;
  while (i < bytes.length && shift < 64) {
    final b = bytes[i++];
    result |= (b & 0x7F) << shift;
    if ((b & 0x80) == 0) {
      return (result, i);
    }
    shift += 7;
  }
  return (0, -1);
}

int _skipWireField(Uint8List bytes, int offset, int wireType) {
  switch (wireType) {
    case 0:
      final (_, next) = _readVarint(bytes, offset);
      return next;
    case 1:
      return offset + 8 <= bytes.length ? offset + 8 : -1;
    case 5:
      return offset + 4 <= bytes.length ? offset + 4 : -1;
    default:
      return -1;
  }
}

final RegExp _simpleEmailRe = RegExp(r'^[^\s@]+@[^\s@]+\.[^\s@]+$');

/// Evaluates intrinsic constraints (`a11y_required`, `min_length`, `max_length`,
/// `min_value`, `max_value`, `input_type` email/url) and declarative
/// `UINode.validation_rules` against [value], returning the first failing
/// message or `null` when valid.
String? evaluateAetherNodeValidation({
  required UpbTree tree,
  required UpbNode node,
  required String value,
  required String Function(ClientExpr? expr, [Uint8List? rowScope])
  evaluateExpr,
}) {
  final vp = tree.viewportPtr;
  if (vp == 0 || !tree.isValid(node) || node.disabled(vp)) {
    return null;
  }
  final rules = readAetherValidationRules(tree, node);
  final inputType = InputType.fromValue(node.inputType(vp));
  final isRequired =
      (node.hasA11yRequired(vp) && node.a11yRequired(vp)) ||
      rules.any((r) => r.ruleType.trim().toLowerCase() == 'required');

  if (value.trim().isEmpty) {
    if (!isRequired) {
      return null;
    }
    final reqRule = rules
        .where((r) => r.ruleType.trim().toLowerCase() == 'required')
        .firstOrNull;
    return (reqRule != null && reqRule.errorMessage.isNotEmpty)
        ? reqRule.errorMessage
        : 'This field is required.';
  }

  final minLen = node.minLength(vp);
  if (minLen > 0 && value.length < minLen) {
    return 'Please lengthen this text to $minLen characters or more.';
  }
  final maxLen = node.maxLength(vp);
  if (maxLen > 0 && value.length > maxLen) {
    return 'Please shorten this text to $maxLen characters or fewer.';
  }

  if (inputType == InputType.email && !_simpleEmailRe.hasMatch(value)) {
    return 'Please enter a valid email address.';
  }
  if (inputType == InputType.url) {
    final uri = Uri.tryParse(value);
    if (uri == null || !uri.hasScheme || uri.host.isEmpty) {
      return 'Please enter a valid URL.';
    }
  }

  final numVal = double.tryParse(value);
  if (node.hasMinValueNumber(vp)) {
    final minNum = node.minValueNumber(vp);
    if (numVal != null && numVal < minNum) {
      return 'Value must be greater than or equal to ${_trimNum(minNum)}.';
    }
  }
  if (node.hasMaxValueNumber(vp)) {
    final maxNum = node.maxValueNumber(vp);
    if (numVal != null && numVal > maxNum) {
      return 'Value must be less than or equal to ${_trimNum(maxNum)}.';
    }
  }

  if (node.hasMinValueIso8601(vp)) {
    final minIso = node.minValueIso8601(vp);
    if (minIso.isNotEmpty && _compareTemporalStrings(value, minIso) < 0) {
      return 'Value must be $minIso or later.';
    }
  }
  if (node.hasMaxValueIso8601(vp)) {
    final maxIso = node.maxValueIso8601(vp);
    if (maxIso.isNotEmpty && _compareTemporalStrings(value, maxIso) > 0) {
      return 'Value must be $maxIso or earlier.';
    }
  }

  for (final rule in rules) {
    final kind = rule.ruleType.trim().toLowerCase();
    String msg(String fallback) =>
        rule.errorMessage.isNotEmpty ? rule.errorMessage : fallback;
    switch (kind) {
      case 'required':
        if (value.trim().isEmpty) {
          return msg('This field is required.');
        }
      case 'minlength' || 'min_length':
        final bound = int.tryParse(rule.pattern);
        if (bound != null && value.length < bound) {
          return msg('Minimum length is $bound.');
        }
      case 'maxlength' || 'max_length':
        final bound = int.tryParse(rule.pattern);
        if (bound != null && value.length > bound) {
          return msg('Maximum length is $bound.');
        }
      case 'min':
        final bound = double.tryParse(rule.pattern);
        if (bound != null && numVal != null && numVal < bound) {
          return msg('Minimum value is ${_trimNum(bound)}.');
        }
        if (bound == null &&
            rule.pattern.isNotEmpty &&
            _compareTemporalStrings(value, rule.pattern) < 0) {
          return msg('Value must be ${rule.pattern} or later.');
        }
      case 'max':
        final bound = double.tryParse(rule.pattern);
        if (bound != null && numVal != null && numVal > bound) {
          return msg('Maximum value is ${_trimNum(bound)}.');
        }
        if (bound == null &&
            rule.pattern.isNotEmpty &&
            _compareTemporalStrings(value, rule.pattern) > 0) {
          return msg('Value must be ${rule.pattern} or earlier.');
        }
      case 'email':
        if (!_simpleEmailRe.hasMatch(value)) {
          return msg('Please enter a valid email address.');
        }
      case 'url':
        final uri = Uri.tryParse(value);
        if (uri == null || !uri.hasScheme || uri.host.isEmpty) {
          return msg('Please enter a valid URL.');
        }
      case 'pattern' || 'regex':
        if (rule.pattern.isNotEmpty) {
          try {
            final reg = RegExp('^(:?${rule.pattern})\$');
            if (!reg.hasMatch(value)) {
              return msg('Please match the requested format.');
            }
          } on FormatException {
            // Malformed regex is ignored rather than crashing rendering.
          }
        }
      case 'custom' || 'cel':
        final cel = rule.celCondition;
        if (cel != null && cel.rawProto.isNotEmpty) {
          final res = evaluateExpr(cel).trim().toLowerCase();
          if (res != 'true' && res != '1') {
            return msg('Invalid value.');
          }
        }
    }
  }
  return null;
}

String _trimNum(double v) =>
    v == v.truncateToDouble() ? v.toInt().toString() : v.toString();

int _compareTemporalStrings(String a, String b) {
  final da = DateTime.tryParse(a);
  final db = DateTime.tryParse(b);
  if (da != null && db != null) {
    return da.compareTo(db);
  }
  return a.compareTo(b);
}

/// Inline borderless editable text widget for `TEXT` nodes with
/// `contentEditable="true"` or `"plaintext-only"`.
final class ContentEditableText extends StatefulWidget {
  /// Creates a content-editable text widget.
  const ContentEditableText({
    required this.controller,
    required this.handle,
    required this.slotKey,
    required this.textStyle,
    required this.textAlign,
    required this.textDirection,
    required this.onInputValue,
    required this.onChangeValue,
    this.padding,
    super.key,
  });

  /// Owning runtime controller.
  final RuntimeController controller;

  /// Node handle in the UPB arena.
  final int handle;

  /// Stable control slot identifier.
  final String slotKey;

  /// Resolved typography style.
  final TextStyle textStyle;

  /// Resolved text alignment.
  final TextAlign textAlign;

  /// Resolved text direction.
  final TextDirection textDirection;

  /// Callback fired on every edit (`onInput`).
  final void Function(String value) onInputValue;

  /// Callback fired when focus leaves after modifying text (`onChange`).
  final void Function(String value) onChangeValue;

  /// Optional CSS padding around the inline editor.
  final EdgeInsets? padding;

  @override
  State<ContentEditableText> createState() => _ContentEditableTextState();
}

final class _ContentEditableTextState extends State<ContentEditableText> {
  String _valueOnFocus = '';
  bool _wasFocused = false;
  FocusNode? _watchedFocus;

  String _readInitialText() {
    final tree = widget.controller.tree;
    final vp = tree.viewportPtr;
    final node = UpbNode(widget.handle);
    if (vp == 0 || !tree.isValid(node)) {
      return '';
    }
    final store = widget.controller.stateStore;
    final rawKey = node.inputStateKey(vp);
    if (rawKey.isNotEmpty) {
      final effKey = StateWriteGate.controlReadKey(
        key: rawKey,
        isTrusted: store.isRouteTrusted,
      );
      final bound = store.getString(effKey);
      if (bound != null) {
        return bound;
      }
    }
    return tree.renderedText(node);
  }

  void _attachFocus(FocusNode fn) {
    if (identical(_watchedFocus, fn)) {
      return;
    }
    _watchedFocus?.removeListener(_onFocusChange);
    _watchedFocus = fn;
    _wasFocused = fn.hasFocus;
    fn.addListener(_onFocusChange);
  }

  void _onFocusChange() {
    final fn = _watchedFocus;
    if (fn == null || !mounted) {
      return;
    }
    final tc = widget.controller.textControllerFor(
      '${widget.slotKey}:ce',
      _readInitialText(),
    );
    if (fn.hasFocus && !_wasFocused) {
      _valueOnFocus = tc.text;
    } else if (!fn.hasFocus && _wasFocused) {
      if (tc.text != _valueOnFocus) {
        widget.onChangeValue(tc.text);
      }
    }
    _wasFocused = fn.hasFocus;
  }

  @override
  void dispose() {
    _watchedFocus?.removeListener(_onFocusChange);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final tree = widget.controller.tree;
    final vp = tree.viewportPtr;
    final node = UpbNode(widget.handle);
    final initial = _readInitialText();
    final tcKey = '${widget.slotKey}:ce';
    final tc = widget.controller.textControllerFor(tcKey, initial);
    final fn = widget.controller.focusNodeFor(widget.slotKey);
    _attachFocus(fn);
    if (!fn.hasFocus && tc.text != initial) {
      tc.value = tc.value.copyWith(
        text: initial,
        selection: TextSelection.collapsed(offset: initial.length),
        composing: TextRange.empty,
      );
    }
    final disabled = vp != 0 && tree.isValid(node) && node.disabled(vp);
    final readOnly = vp != 0 && tree.isValid(node) && node.readOnly(vp);
    Widget editor = EditableText(
      key: widget.controller.editableTextKeyFor(tcKey),
      controller: tc,
      focusNode: fn,
      readOnly: disabled || readOnly,
      maxLines: null,
      textAlign: widget.textAlign,
      textDirection: widget.textDirection,
      style: widget.textStyle,
      cursorColor: widget.textStyle.color ?? const Color(0xFF2563EB),
      backgroundCursorColor: const Color(0xFF94A3B8),
      onChanged: (next) {
        final store = widget.controller.stateStore;
        if (vp != 0 && tree.isValid(node)) {
          final rawKey = node.inputStateKey(vp);
          if (rawKey.isNotEmpty) {
            store.writeGated(
              key: rawKey,
              value: next,
              source: StateWriteSource.layoutCommand,
              isTrusted: store.isRouteTrusted,
            );
          }
        }
        widget.onInputValue(next);
      },
    );
    if (widget.padding != null) {
      editor = Padding(padding: widget.padding!, child: editor);
    }
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: disabled ? null : fn.requestFocus,
      child: editor,
    );
  }
}

/// File picker input widget (`INPUT_TYPE_FILE`) honoring `accepted_media_types`,
/// `allows_multiple_selection`, and route trust gating.
final class FileInputControl extends StatefulWidget {
  /// Creates a file input control.
  const FileInputControl({
    required this.controller,
    required this.node,
    required this.isDark,
    required this.isHighContrast,
    required this.textStyle,
    required this.onChanged,
    super.key,
  });

  /// Owning runtime controller.
  final RuntimeController controller;

  /// File input node in the UPB arena.
  final UpbNode node;

  /// Active dark-mode flag.
  final bool isDark;

  /// Active high-contrast flag.
  final bool isHighContrast;

  /// Resolved typography style.
  final TextStyle textStyle;

  /// Fired when files are chosen (`onChange`).
  final void Function(String urisJoined) onChanged;

  @override
  State<FileInputControl> createState() => _FileInputControlState();
}

final class _FileInputControlState extends State<FileInputControl> {
  String _localNames = '';

  @override
  Widget build(BuildContext context) {
    final vp = widget.controller.viewportPtr;
    if (vp == 0 || !widget.controller.tree.isValid(widget.node)) {
      return const SizedBox.shrink();
    }
    final store = widget.controller.stateStore;
    final isTrusted = store.isRouteTrusted;
    final allowMultiple = widget.node.allowsMultipleSelection(vp);
    final mimeTypes = readAetherAcceptedMimeTypes(vp, widget.node);
    final disabled = widget.node.disabled(vp) || !isTrusted;
    final rawKey = widget.node.inputStateKey(vp);
    final nameKey = rawKey.isNotEmpty
        ? StateWriteGate.controlReadKey(
            key: '$rawKey.name',
            isTrusted: isTrusted,
          )
        : '';
    final storedNames = nameKey.isNotEmpty
        ? (store.getString(nameKey) ?? '')
        : _localNames;
    final buttonText = allowMultiple ? 'Choose files' : 'Choose file';
    final statusText = storedNames.isNotEmpty ? storedNames : 'No file chosen';

    final btnBg =
        resolveAetherTokenColor(
          'color-surface-container',
          dark: widget.isDark,
          highContrast: widget.isHighContrast,
        ) ??
        (widget.isDark ? const Color(0xFF1E293B) : const Color(0xFFF1F5F9));
    final borderColor =
        resolveAetherTokenColor(
          'color-border',
          dark: widget.isDark,
          highContrast: widget.isHighContrast,
        ) ??
        const Color(0xFFCBD5E1);
    final subtleColor =
        resolveAetherTokenColor(
          'color-text-subtle',
          dark: widget.isDark,
          highContrast: widget.isHighContrast,
        ) ??
        (widget.isDark ? const Color(0xFF94A3B8) : const Color(0xFF64748B));

    Widget row = Row(
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: disabled
              ? null
              : () async {
                  final adapter = widget.controller.filePickerAdapter;
                  if (adapter == null) {
                    return;
                  }
                  final picked = await adapter(
                    mimeTypes: mimeTypes,
                    allowMultiple: allowMultiple,
                  );
                  if (!mounted || picked.isEmpty) {
                    return;
                  }
                  final chosen = allowMultiple ? picked : picked.take(1);
                  final uris = chosen.map((f) => f.uri).join('\n');
                  final names = chosen.map((f) => f.name).join(', ');
                  if (rawKey.isNotEmpty) {
                    store
                      ..writeGated(
                        key: rawKey,
                        value: uris,
                        source: StateWriteSource.layoutCommand,
                        isTrusted: isTrusted,
                      )
                      ..writeGated(
                        key: '$rawKey.name',
                        value: names,
                        source: StateWriteSource.layoutCommand,
                        isTrusted: isTrusted,
                      );
                  }
                  setState(() => _localNames = names);
                  widget.onChanged(uris);
                },
          child: DecoratedBox(
            decoration: BoxDecoration(
              color: btnBg,
              border: Border.all(color: borderColor),
              borderRadius: const BorderRadius.all(Radius.circular(6)),
            ),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
              child: Text(buttonText, style: widget.textStyle),
            ),
          ),
        ),
        const SizedBox(width: 10),
        Flexible(
          child: Text(
            statusText,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: widget.textStyle.copyWith(color: subtleColor),
          ),
        ),
      ],
    );

    if (disabled) {
      row = Opacity(opacity: 0.5, child: IgnorePointer(child: row));
    }
    return row;
  }
}

/// Decoded `<option>` item including optional `<optgroup>` `group_label`.
final class SelectOptionItem {
  /// Creates a decoded select option item.
  const SelectOptionItem({
    required this.value,
    required this.label,
    required this.groupLabel,
    required this.enabled,
    required this.isSelected,
  });

  /// Submitted value (`label` when `SelectOption.value` is empty).
  final String value;

  /// Display label shown to the user.
  final String label;

  /// `<optgroup label="...">` heading (`""` when ungrouped).
  final String groupLabel;

  /// Whether this option can be selected.
  final bool enabled;

  /// Whether this option is marked `selected` in the layout.
  final bool isSelected;
}

/// Reads all `UINode.select_options` on [node], including `group_label`.
List<SelectOptionItem> readAetherSelectOptions(int viewportPtr, UpbNode node) {
  final count = node.selectOptionsCount(viewportPtr);
  if (count <= 0) {
    return const <SelectOptionItem>[];
  }
  final out = <SelectOptionItem>[];
  final seen = <String>{};
  for (var i = 0; i < count; i++) {
    final label = node.selectOptionsLabel(viewportPtr, i);
    final rawVal = node.selectOptionsValue(viewportPtr, i);
    final optVal = rawVal.isNotEmpty ? rawVal : label;
    if (!seen.add(optVal)) {
      continue;
    }
    out.add(
      SelectOptionItem(
        value: optVal,
        label: label,
        groupLabel: node.selectOptionsGroupLabel(viewportPtr, i),
        enabled: !node.selectOptionsDisabled(viewportPtr, i),
        isSelected: node.selectOptionsIsSelected(viewportPtr, i),
      ),
    );
  }
  return out;
}

/// Opens a pure-Flutter modal sheet inside [controller]'s overlay layer for a
/// grouped or multi-select `PICKER`.
void showAetherSelectOptionsModal({
  required RuntimeController controller,
  required List<SelectOptionItem> options,
  required String initialSelection,
  required bool allowMultiple,
  required bool isDark,
  required void Function(String nextValue) onSelect,
}) {
  var current = initialSelection;
  controller.showCustomModalOverlay((context) {
    return StatefulBuilder(
      builder: (context, setModalState) {
        final selectedSet = allowMultiple
            ? current
                  .split(',')
                  .map((s) => s.trim())
                  .where((s) => s.isNotEmpty)
                  .toSet()
            : <String>{if (current.isNotEmpty) current};
        final surface = isDark
            ? const Color(0xFF1E293B)
            : const Color(0xFFFFFFFF);
        final border = isDark
            ? const Color(0xFF334155)
            : const Color(0xFFE2E8F0);
        final textCol = isDark
            ? const Color(0xFFF8FAFC)
            : const Color(0xFF0F172A);
        final subtleCol = isDark
            ? const Color(0xFF94A3B8)
            : const Color(0xFF64748B);
        final primary =
            resolveAetherTokenColor('color-primary', dark: isDark) ??
            const Color(0xFF2563EB);

        final rows = <Widget>[];
        String? activeGroup;
        for (final opt in options) {
          if (opt.groupLabel.isNotEmpty && opt.groupLabel != activeGroup) {
            activeGroup = opt.groupLabel;
            rows.add(
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 10, 16, 4),
                child: Text(
                  opt.groupLabel,
                  style: TextStyle(
                    fontSize: 12,
                    fontWeight: FontWeight.w700,
                    color: subtleCol,
                  ),
                ),
              ),
            );
          } else if (opt.groupLabel.isEmpty && activeGroup != null) {
            activeGroup = null;
          }
          final checked = selectedSet.contains(opt.value);
          rows.add(
            GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: !opt.enabled
                  ? null
                  : () {
                      if (allowMultiple) {
                        if (!selectedSet.add(opt.value)) {
                          selectedSet.remove(opt.value);
                        }
                        final joined = options
                            .where((o) => selectedSet.contains(o.value))
                            .map((o) => o.value)
                            .join(',');
                        setModalState(() => current = joined);
                        onSelect(joined);
                      } else {
                        onSelect(opt.value);
                        controller.dismissCustomModalOverlay();
                      }
                    },
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: 16,
                  vertical: 10,
                ),
                child: Row(
                  children: <Widget>[
                    Expanded(
                      child: Text(
                        opt.label.isNotEmpty ? opt.label : opt.value,
                        style: TextStyle(
                          fontSize: 14,
                          fontWeight: checked
                              ? FontWeight.w600
                              : FontWeight.w400,
                          color: opt.enabled ? textCol : subtleCol,
                        ),
                      ),
                    ),
                    if (checked)
                      Text(
                        '✓',
                        style: TextStyle(
                          fontSize: 14,
                          fontWeight: FontWeight.w700,
                          color: primary,
                        ),
                      ),
                  ],
                ),
              ),
            ),
          );
        }

        return Stack(
          fit: StackFit.expand,
          children: <Widget>[
            GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: controller.dismissCustomModalOverlay,
              child: const ColoredBox(color: Color(0x66000000)),
            ),
            Center(
              child: ConstrainedBox(
                constraints: const BoxConstraints(
                  maxWidth: 320,
                  maxHeight: 400,
                ),
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: surface,
                    border: Border.all(color: border),
                    borderRadius: const BorderRadius.all(Radius.circular(12)),
                  ),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: <Widget>[
                      Flexible(
                        child: SingleChildScrollView(
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: rows,
                          ),
                        ),
                      ),
                      if (allowMultiple)
                        GestureDetector(
                          behavior: HitTestBehavior.opaque,
                          onTap: controller.dismissCustomModalOverlay,
                          child: DecoratedBox(
                            decoration: BoxDecoration(
                              border: Border(top: BorderSide(color: border)),
                            ),
                            child: Padding(
                              padding: const EdgeInsets.symmetric(vertical: 10),
                              child: Text(
                                'Done',
                                textAlign: TextAlign.center,
                                style: TextStyle(
                                  fontSize: 14,
                                  fontWeight: FontWeight.w600,
                                  color: primary,
                                ),
                              ),
                            ),
                          ),
                        ),
                    ],
                  ),
                ),
              ),
            ),
          ],
        );
      },
    );
  });
}

/// Opens a pure-Flutter temporal (`date`, `time`, `dateTime`) or `color`
/// modal picker clamped to `min_value.iso_8601` / `max_value.iso_8601`.
void showAetherValuePickerModal({
  required RuntimeController controller,
  required InputType inputType,
  required String currentValue,
  required String minIso8601,
  required String maxIso8601,
  required bool isDark,
  required void Function(String nextValue) onCommit,
}) {
  if (inputType == InputType.color) {
    _showColorModal(
      controller: controller,
      currentValue: currentValue,
      isDark: isDark,
      onCommit: onCommit,
    );
    return;
  }

  final now = DateTime.now();
  var parsed = _parseIsoTemporal(currentValue, inputType) ?? now;
  final minDt = _parseIsoTemporal(minIso8601, inputType);
  final maxDt = _parseIsoTemporal(maxIso8601, inputType);
  if (minDt != null && parsed.isBefore(minDt)) {
    parsed = minDt;
  }
  if (maxDt != null && parsed.isAfter(maxDt)) {
    parsed = maxDt;
  }

  controller.showCustomModalOverlay((context) {
    var year = parsed.year;
    var month = parsed.month;
    var day = parsed.day;
    var hour = parsed.hour;
    var minute = parsed.minute;

    return StatefulBuilder(
      builder: (context, setModalState) {
        final maxDay = DateTime(year, month + 1, 0).day;
        if (day > maxDay) {
          day = maxDay;
        }
        var candidate = DateTime(year, month, day, hour, minute);
        if (minDt != null && candidate.isBefore(minDt)) {
          candidate = minDt;
          year = candidate.year;
          month = candidate.month;
          day = candidate.day;
          hour = candidate.hour;
          minute = candidate.minute;
        }
        if (maxDt != null && candidate.isAfter(maxDt)) {
          candidate = maxDt;
          year = candidate.year;
          month = candidate.month;
          day = candidate.day;
          hour = candidate.hour;
          minute = candidate.minute;
        }

        final formatted = _formatIsoTemporal(candidate, inputType);
        final surface = isDark
            ? const Color(0xFF1E293B)
            : const Color(0xFFFFFFFF);
        final border = isDark
            ? const Color(0xFF334155)
            : const Color(0xFFE2E8F0);
        final textCol = isDark
            ? const Color(0xFFF8FAFC)
            : const Color(0xFF0F172A);
        final primary =
            resolveAetherTokenColor('color-primary', dark: isDark) ??
            const Color(0xFF2563EB);

        Widget stepper(
          String label,
          String valueLabel,
          VoidCallback onDec,
          VoidCallback onInc,
        ) {
          return Padding(
            padding: const EdgeInsets.symmetric(vertical: 4),
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: <Widget>[
                Text(label, style: TextStyle(fontSize: 13, color: textCol)),
                Row(
                  mainAxisSize: MainAxisSize.min,
                  children: <Widget>[
                    GestureDetector(
                      onTap: onDec,
                      child: Padding(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 10,
                          vertical: 4,
                        ),
                        child: Text(
                          '−',
                          style: TextStyle(
                            fontSize: 16,
                            fontWeight: FontWeight.w700,
                            color: primary,
                          ),
                        ),
                      ),
                    ),
                    SizedBox(
                      width: 56,
                      child: Text(
                        valueLabel,
                        textAlign: TextAlign.center,
                        style: TextStyle(
                          fontSize: 14,
                          fontWeight: FontWeight.w600,
                          color: textCol,
                        ),
                      ),
                    ),
                    GestureDetector(
                      onTap: onInc,
                      child: Padding(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 10,
                          vertical: 4,
                        ),
                        child: Text(
                          '+',
                          style: TextStyle(
                            fontSize: 16,
                            fontWeight: FontWeight.w700,
                            color: primary,
                          ),
                        ),
                      ),
                    ),
                  ],
                ),
              ],
            ),
          );
        }

        final showDate =
            inputType == InputType.date || inputType == InputType.dateTime;
        final showTime =
            inputType == InputType.time || inputType == InputType.dateTime;

        return Stack(
          fit: StackFit.expand,
          children: <Widget>[
            GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: controller.dismissCustomModalOverlay,
              child: const ColoredBox(color: Color(0x66000000)),
            ),
            Center(
              child: SizedBox(
                width: 300,
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: surface,
                    border: Border.all(color: border),
                    borderRadius: const BorderRadius.all(Radius.circular(12)),
                  ),
                  child: Padding(
                    padding: const EdgeInsets.all(16),
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: <Widget>[
                        Text(
                          formatted,
                          textAlign: TextAlign.center,
                          style: TextStyle(
                            fontSize: 15,
                            fontWeight: FontWeight.w700,
                            color: textCol,
                          ),
                        ),
                        const SizedBox(height: 12),
                        if (showDate) ...<Widget>[
                          stepper(
                            'Year',
                            year.toString().padLeft(4, '0'),
                            () => setModalState(() => year -= 1),
                            () => setModalState(() => year += 1),
                          ),
                          stepper(
                            'Month',
                            month.toString().padLeft(2, '0'),
                            () => setModalState(
                              () => month = month > 1 ? month - 1 : 12,
                            ),
                            () => setModalState(
                              () => month = month < 12 ? month + 1 : 1,
                            ),
                          ),
                          stepper(
                            'Day',
                            day.toString().padLeft(2, '0'),
                            () => setModalState(
                              () => day = day > 1 ? day - 1 : maxDay,
                            ),
                            () => setModalState(
                              () => day = day < maxDay ? day + 1 : 1,
                            ),
                          ),
                        ],
                        if (showTime) ...<Widget>[
                          stepper(
                            'Hour',
                            hour.toString().padLeft(2, '0'),
                            () => setModalState(() => hour = (hour + 23) % 24),
                            () => setModalState(() => hour = (hour + 1) % 24),
                          ),
                          stepper(
                            'Minute',
                            minute.toString().padLeft(2, '0'),
                            () => setModalState(
                              () => minute = (minute + 59) % 60,
                            ),
                            () =>
                                setModalState(() => minute = (minute + 1) % 60),
                          ),
                        ],
                        const SizedBox(height: 12),
                        Row(
                          mainAxisAlignment: MainAxisAlignment.end,
                          children: <Widget>[
                            GestureDetector(
                              onTap: controller.dismissCustomModalOverlay,
                              child: Padding(
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 12,
                                  vertical: 6,
                                ),
                                child: Text(
                                  'Cancel',
                                  style: TextStyle(
                                    fontSize: 14,
                                    color: textCol,
                                  ),
                                ),
                              ),
                            ),
                            const SizedBox(width: 8),
                            GestureDetector(
                              onTap: () {
                                onCommit(formatted);
                                controller.dismissCustomModalOverlay();
                              },
                              child: DecoratedBox(
                                decoration: BoxDecoration(
                                  color: primary,
                                  borderRadius: const BorderRadius.all(
                                    Radius.circular(6),
                                  ),
                                ),
                                child: const Padding(
                                  padding: EdgeInsets.symmetric(
                                    horizontal: 14,
                                    vertical: 6,
                                  ),
                                  child: Text(
                                    'Apply',
                                    style: TextStyle(
                                      fontSize: 14,
                                      fontWeight: FontWeight.w600,
                                      color: Color(0xFFFFFFFF),
                                    ),
                                  ),
                                ),
                              ),
                            ),
                          ],
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ],
        );
      },
    );
  });
}

const List<String> _presetColorHexes = <String>[
  '#EF4444',
  '#F97316',
  '#EAB308',
  '#22C55E',
  '#14B8A6',
  '#0EA5E9',
  '#2563EB',
  '#6366F1',
  '#A855F7',
  '#EC4899',
  '#0F172A',
  '#FFFFFF',
];

void _showColorModal({
  required RuntimeController controller,
  required String currentValue,
  required bool isDark,
  required void Function(String nextValue) onCommit,
}) {
  final surface = isDark ? const Color(0xFF1E293B) : const Color(0xFFFFFFFF);
  final border = isDark ? const Color(0xFF334155) : const Color(0xFFE2E8F0);
  final textCol = isDark ? const Color(0xFFF8FAFC) : const Color(0xFF0F172A);

  controller.showCustomModalOverlay((context) {
    final hexController = TextEditingController(
      text: currentValue.trim().isNotEmpty ? currentValue.trim() : '#2563eb',
    );
    final hexFocus = FocusNode();
    return Stack(
      fit: StackFit.expand,
      children: <Widget>[
        GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: controller.dismissCustomModalOverlay,
          child: const ColoredBox(color: Color(0x66000000)),
        ),
        Center(
          child: SizedBox(
            width: 280,
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: surface,
                border: Border.all(color: border),
                borderRadius: const BorderRadius.all(Radius.circular(12)),
              ),
              child: Padding(
                padding: const EdgeInsets.all(16),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: <Widget>[
                    Text(
                      'Select color',
                      style: TextStyle(
                        fontSize: 14,
                        fontWeight: FontWeight.w600,
                        color: textCol,
                      ),
                    ),
                    const SizedBox(height: 12),
                    Wrap(
                      spacing: 10,
                      runSpacing: 10,
                      children: <Widget>[
                        for (final hex in _presetColorHexes)
                          GestureDetector(
                            onTap: () {
                              onCommit(hex.toLowerCase());
                              controller.dismissCustomModalOverlay();
                            },
                            child: SizedBox(
                              width: 34,
                              height: 34,
                              child: DecoratedBox(
                                decoration: BoxDecoration(
                                  color: parseAetherHexColor(hex),
                                  shape: BoxShape.circle,
                                  border: Border.all(
                                    color:
                                        hex.toLowerCase() ==
                                            currentValue.trim().toLowerCase()
                                        ? textCol
                                        : border,
                                    width:
                                        hex.toLowerCase() ==
                                            currentValue.trim().toLowerCase()
                                        ? 2.5
                                        : 1.0,
                                  ),
                                ),
                              ),
                            ),
                          ),
                      ],
                    ),
                    const SizedBox(height: 12),
                    Row(
                      children: <Widget>[
                        Expanded(
                          child: DecoratedBox(
                            decoration: BoxDecoration(
                              border: Border.all(color: border),
                              borderRadius: const BorderRadius.all(
                                Radius.circular(6),
                              ),
                            ),
                            child: Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 8,
                                vertical: 6,
                              ),
                              child: EditableText(
                                controller: hexController,
                                focusNode: hexFocus,
                                style: TextStyle(
                                  fontFamily: 'AetherMono',
                                  fontSize: 12,
                                  color: textCol,
                                ),
                                cursorColor: textCol,
                                backgroundCursorColor: const Color(0xFF9E9E9E),
                                onSubmitted: (val) {
                                  final norm = val.trim().startsWith('#')
                                      ? val.trim().toLowerCase()
                                      : '#${val.trim().toLowerCase()}';
                                  onCommit(norm);
                                  controller.dismissCustomModalOverlay();
                                },
                              ),
                            ),
                          ),
                        ),
                        const SizedBox(width: 8),
                        GestureDetector(
                          onTap: () {
                            final raw = hexController.text.trim();
                            if (raw.isNotEmpty) {
                              final norm = raw.startsWith('#')
                                  ? raw.toLowerCase()
                                  : '#${raw.toLowerCase()}';
                              onCommit(norm);
                            }
                            controller.dismissCustomModalOverlay();
                          },
                          child: DecoratedBox(
                            decoration: const BoxDecoration(
                              color: Color(0xFF2563EB),
                              borderRadius: BorderRadius.all(
                                Radius.circular(6),
                              ),
                            ),
                            child: const Padding(
                              padding: EdgeInsets.symmetric(
                                horizontal: 10,
                                vertical: 6,
                              ),
                              child: Text(
                                'Apply',
                                style: TextStyle(
                                  fontSize: 12,
                                  fontWeight: FontWeight.w600,
                                  color: Color(0xFFFFFFFF),
                                ),
                              ),
                            ),
                          ),
                        ),
                      ],
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ],
    );
  });
}

/// Parses a `#RRGGBB` or `#RGB` color string, defaulting to `#000000`.
Color parseAetherHexColor(String raw) {
  var clean = raw.trim();
  if (clean.startsWith('#')) {
    clean = clean.substring(1);
  }
  if (clean.length == 3) {
    clean =
        '${clean[0]}${clean[0]}${clean[1]}${clean[1]}${clean[2]}${clean[2]}';
  }
  if (clean.length == 6) {
    final rgb = int.tryParse(clean, radix: 16);
    if (rgb != null) {
      return Color(0xFF000000 | rgb);
    }
  }
  return const Color(0xFF000000);
}

DateTime? _parseIsoTemporal(String raw, InputType kind) {
  final trimmed = raw.trim();
  if (trimmed.isEmpty) {
    return null;
  }
  if (kind == InputType.time && !trimmed.contains('-')) {
    final parts = trimmed.split(':');
    if (parts.length >= 2) {
      final h = int.tryParse(parts[0]);
      final m = int.tryParse(parts[1]);
      if (h != null && m != null) {
        return DateTime(2000, 1, 1, h.clamp(0, 23), m.clamp(0, 59));
      }
    }
  }
  return DateTime.tryParse(trimmed);
}

String _formatIsoTemporal(DateTime dt, InputType kind) {
  final y = dt.year.toString().padLeft(4, '0');
  final mo = dt.month.toString().padLeft(2, '0');
  final d = dt.day.toString().padLeft(2, '0');
  final h = dt.hour.toString().padLeft(2, '0');
  final mi = dt.minute.toString().padLeft(2, '0');
  return switch (kind) {
    InputType.time => '$h:$mi',
    InputType.dateTime => '$y-$mo-${d}T$h:$mi',
    _ => '$y-$mo-$d',
  };
}

/// Formats a `Map<String, String>` form payload deterministically as JSON for
/// `__form_<id>`.
String encodeAetherFormPayloadJson(Map<String, String> fields) {
  final keys = fields.keys.toList()..sort();
  return jsonEncode(<String, String>{for (final k in keys) k: fields[k]!});
}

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

/// Binary cursor readers for Aether's compact UPB wire format (`cursor_codec.rs`
/// and `proto_cursor.rs`), keeping the Flutter SDK free of a Dart protobuf
/// runtime.
library;

import 'dart:convert';
import 'dart:typed_data';

import '../ffi/core_bridge.dart';
import '../ffi/upb_ffi_utils.dart';

/// Message kind tags accepted by `c_aether_proto_to_cursor`.
abstract final class ProtoCursorKind {
  static const int command = 0;
  static const int action = 1;
  static const int expr = 2;
  static const int literalValue = 3;
  static const int pluginCall = 4;
  static const int scriptExecutionResponse = 5;
  static const int svgScene = 6;
}

/// Converts serialized protobuf [bytes] of [kind] into compact cursor bytes via
/// Rust's UPB parser (`c_aether_proto_to_cursor`), or `null` if invalid.
Uint8List? protoBytesToCursor(int kind, Uint8List bytes) => withNativeBytes(
  bytes,
  (ptr, len) => cBridgeReadOptionalBytes(
    (ob, bc) => c_aether_proto_to_cursor(kind, ptr, len, ob, bc),
    c_aether_read_result_bytes,
  ),
);

/// Little-endian bounds-checked binary cursor matching `core/src/cursor_codec.rs`.
final class UpbBinaryCursor {
  UpbBinaryCursor(this._bytes) : _view = ByteData.sublistView(_bytes);

  final Uint8List _bytes;
  final ByteData _view;
  int _offset = 0;

  int get offset => _offset;
  int get length => _bytes.length;
  int get remaining => _bytes.length - _offset;
  bool get isAtEnd => _offset >= _bytes.length;

  void _require(int count) {
    if (_offset + count > _bytes.length) {
      throw FormatException(
        'UpbBinaryCursor truncated: needed $count bytes at $_offset '
        '(total ${_bytes.length}).',
      );
    }
  }

  int readByte() {
    _require(1);
    final v = _bytes[_offset];
    _offset += 1;
    return v;
  }

  bool readBool() => readByte() != 0;

  int readInt32() {
    _require(4);
    final v = _view.getInt32(_offset, Endian.little);
    _offset += 4;
    return v;
  }

  int readInt64() {
    _require(8);
    final v = _view.getInt64(_offset, Endian.little);
    _offset += 8;
    return v;
  }

  double readFloat32() {
    _require(4);
    final v = _view.getFloat32(_offset, Endian.little);
    _offset += 4;
    return v;
  }

  double readFloat64() {
    _require(8);
    final v = _view.getFloat64(_offset, Endian.little);
    _offset += 8;
    return v;
  }

  Uint8List readBytes() {
    final len = readInt32();
    if (len <= 0) {
      return Uint8List(0);
    }
    _require(len);
    final slice = Uint8List.fromList(
      Uint8List.sublistView(_bytes, _offset, _offset + len),
    );
    _offset += len;
    return slice;
  }

  String readString() {
    final len = readInt32();
    if (len <= 0) {
      return '';
    }
    _require(len);
    final slice = Uint8List.sublistView(_bytes, _offset, _offset + len);
    _offset += len;
    return utf8.decode(slice, allowMalformed: true);
  }

  String? readNullableString() => readBool() ? readString() : null;

  List<String> readStringList() {
    final count = readInt32();
    if (count <= 0) {
      return const <String>[];
    }
    return List<String>.generate(count, (_) => readString(), growable: false);
  }
}

/// Decoded `LiteralValue` from `cursor_codec::write_literal_value`.
final class ClientLiteralValue {
  const ClientLiteralValue({
    this.stringValue,
    this.doubleValue,
    this.boolValue,
    this.intValue,
    this.listValue,
    this.structValue,
  });

  factory ClientLiteralValue.read(UpbBinaryCursor c) {
    final stringValue = c.readBool() ? c.readString() : null;
    final doubleValue = c.readBool() ? c.readFloat64() : null;
    final boolValue = c.readBool() ? c.readBool() : null;
    final intValue = c.readBool() ? c.readInt64() : null;
    List<ClientLiteralValue>? listValue;
    if (c.readBool()) {
      final count = c.readInt32();
      listValue = count <= 0
          ? const <ClientLiteralValue>[]
          : List<ClientLiteralValue>.generate(
              count,
              (_) => ClientLiteralValue.read(c),
              growable: false,
            );
    }
    Map<String, ClientLiteralValue>? structValue;
    if (c.readBool()) {
      final count = c.readInt32();
      final map = <String, ClientLiteralValue>{};
      for (var i = 0; i < count; i++) {
        final k = c.readString();
        map[k] = ClientLiteralValue.read(c);
      }
      structValue = Map<String, ClientLiteralValue>.unmodifiable(map);
    }
    return ClientLiteralValue(
      stringValue: stringValue,
      doubleValue: doubleValue,
      boolValue: boolValue,
      intValue: intValue,
      listValue: listValue,
      structValue: structValue,
    );
  }

  static ClientLiteralValue? fromProtoBytes(Uint8List bytes) {
    final cursorBytes = protoBytesToCursor(ProtoCursorKind.literalValue, bytes);
    if (cursorBytes == null) {
      return null;
    }
    return ClientLiteralValue.read(UpbBinaryCursor(cursorBytes));
  }

  final String? stringValue;
  final double? doubleValue;
  final bool? boolValue;
  final int? intValue;
  final List<ClientLiteralValue>? listValue;
  final Map<String, ClientLiteralValue>? structValue;

  /// Converts this literal into a standard JSON-encodable Dart value matching
  /// `aether_literal_json::literal_value_to_json`.
  Object? toJsonObject() {
    final list = listValue;
    if (list != null) {
      return list.map((item) => item.toJsonObject()).toList(growable: false);
    }
    final st = structValue;
    if (st != null) {
      final keys = st.keys.toList()..sort();
      return <String, Object?>{for (final k in keys) k: st[k]!.toJsonObject()};
    }
    if (stringValue != null) {
      return stringValue;
    }
    if (intValue != null) {
      return intValue;
    }
    final dbl = doubleValue;
    if (dbl != null) {
      return dbl.isFinite ? dbl : null;
    }
    if (boolValue != null) {
      return boolValue;
    }
    return null;
  }

  /// Scalar string representation written into `StateStore` for scalar values,
  /// or canonical JSON text for lists and structs.
  String toStateString() {
    if (stringValue != null) {
      return stringValue!;
    }
    if (intValue != null) {
      return intValue!.toString();
    }
    final dbl = doubleValue;
    if (dbl != null) {
      return cBridgeReadString(
        (ob, bc) => c_aether_js_number_to_string(dbl, ob, bc),
        c_aether_read_result_bytes,
      );
    }
    if (boolValue != null) {
      return boolValue! ? 'true' : 'false';
    }
    if (listValue != null || structValue != null) {
      return jsonEncode(toJsonObject());
    }
    return '';
  }
}

/// Kind of CEL expression decoded by [ClientExpr].
enum ClientExprKind { other, constant, ident, select, call }

/// Decoded CEL expression from `cursor_codec::write_expr`.
///
/// Always carries [rawProto] so full evaluation delegates directly to Rust's
/// `c_aether_aot_evaluate_ast`.
final class ClientExpr {
  const ClientExpr({
    required this.rawProto,
    required this.kind,
    this.constValue,
    this.identName,
    this.selectOperand,
    this.selectField,
    this.selectTestOnly = false,
    this.callTarget,
    this.callFunction,
    this.callArgs = const <ClientExpr>[],
  });

  factory ClientExpr.read(UpbBinaryCursor c) {
    final rawProto = c.readBytes();
    final kindTag = c.readByte();
    switch (kindTag) {
      case 1:
        final constTag = c.readByte();
        Object? val;
        switch (constTag) {
          case 1:
            val = null;
          case 2:
            val = c.readBool();
          case 3:
          case 4:
            val = c.readInt64();
          case 5:
            val = c.readFloat64();
          case 6:
            val = c.readString();
          default:
            val = null;
        }
        return ClientExpr(
          rawProto: rawProto,
          kind: ClientExprKind.constant,
          constValue: val,
        );
      case 2:
        return ClientExpr(
          rawProto: rawProto,
          kind: ClientExprKind.ident,
          identName: c.readString(),
        );
      case 3:
        final op = c.readBool() ? ClientExpr.read(c) : null;
        final field = c.readString();
        final testOnly = c.readBool();
        return ClientExpr(
          rawProto: rawProto,
          kind: ClientExprKind.select,
          selectOperand: op,
          selectField: field,
          selectTestOnly: testOnly,
        );
      case 4:
        final target = c.readBool() ? ClientExpr.read(c) : null;
        final fn = c.readString();
        final argc = c.readInt32();
        final args = argc <= 0
            ? const <ClientExpr>[]
            : List<ClientExpr>.generate(
                argc,
                (_) => ClientExpr.read(c),
                growable: false,
              );
        return ClientExpr(
          rawProto: rawProto,
          kind: ClientExprKind.call,
          callTarget: target,
          callFunction: fn,
          callArgs: args,
        );
      default:
        return ClientExpr(rawProto: rawProto, kind: ClientExprKind.other);
    }
  }

  static ClientExpr? readNullable(UpbBinaryCursor c) =>
      c.readBool() ? ClientExpr.read(c) : null;

  static ClientExpr? fromProtoBytes(Uint8List bytes) {
    final cursorBytes = protoBytesToCursor(ProtoCursorKind.expr, bytes);
    if (cursorBytes == null) {
      return null;
    }
    return ClientExpr.read(UpbBinaryCursor(cursorBytes));
  }

  final Uint8List rawProto;
  final ClientExprKind kind;
  final Object? constValue;
  final String? identName;
  final ClientExpr? selectOperand;
  final String? selectField;
  final bool selectTestOnly;
  final ClientExpr? callTarget;
  final String? callFunction;
  final List<ClientExpr> callArgs;
}

/// Dependency summary of a CEL `Expr` AST returned by `c_aether_expr_reads`.
final class ExprReads {
  const ExprReads({
    required this.stateKey,
    required this.stringConstant,
    required this.idents,
    required this.selectRoots,
    required this.selectPaths,
    required this.calls,
  });

  static ExprReads? fromAstBytes(Uint8List astBytes) {
    final cursorBytes = withNativeBytes(
      astBytes,
      (ptr, len) => cBridgeReadOptionalBytes(
        (ob, bc) => c_aether_expr_reads(ptr, len, ob, bc),
        c_aether_read_result_bytes,
      ),
    );
    if (cursorBytes == null) {
      return null;
    }
    final c = UpbBinaryCursor(cursorBytes);
    return ExprReads(
      stateKey: c.readNullableString(),
      stringConstant: c.readNullableString(),
      idents: c.readStringList(),
      selectRoots: c.readStringList(),
      selectPaths: c.readStringList(),
      calls: c.readStringList(),
    );
  }

  final String? stateKey;
  final String? stringConstant;
  final List<String> idents;
  final List<String> selectRoots;
  final List<String> selectPaths;
  final List<String> calls;
}

/// Base class for typed `Command` payloads (`cursor_codec::write_command` tags
/// `0`..`31`).
sealed class ClientCommandPayload {
  const ClientCommandPayload();
}

final class EmptyCommandPayload extends ClientCommandPayload {
  const EmptyCommandPayload();
}

final class SetStateCommandPayload extends ClientCommandPayload {
  const SetStateCommandPayload({
    required this.key,
    this.value,
    this.valueExpr,
    this.keyExpr,
  });

  final String key;
  final ClientLiteralValue? value;
  final ClientExpr? valueExpr;
  final ClientExpr? keyExpr;
}

final class ToggleStateCommandPayload extends ClientCommandPayload {
  const ToggleStateCommandPayload({required this.key});
  final String key;
}

final class NavigateCommandPayload extends ClientCommandPayload {
  const NavigateCommandPayload({
    required this.screenId,
    this.screenIdExpr,
    this.replace = false,
    this.historyDelta = 0,
    this.prefetchStrategy = 0,
    this.transition = 0,
  });

  final String screenId;
  final ClientExpr? screenIdExpr;
  final bool replace;
  final int historyDelta;
  final int prefetchStrategy;
  final int transition;
}

final class DelayedCommandPayload extends ClientCommandPayload {
  const DelayedCommandPayload({
    required this.delayMs,
    this.command,
    this.delayMsExpr,
  });

  final int delayMs;
  final ClientCommand? command;
  final ClientExpr? delayMsExpr;
}

final class ParallelCommandPayload extends ClientCommandPayload {
  const ParallelCommandPayload({
    required this.commands,
    required this.onSuccess,
    required this.onError,
    required this.errorStateKey,
  });

  final List<ClientCommand> commands;
  final List<ClientCommand> onSuccess;
  final List<ClientCommand> onError;
  final String errorStateKey;
}

final class ServerActionCommandPayload extends ClientCommandPayload {
  const ServerActionCommandPayload({
    required this.url,
    required this.params,
    required this.targetStateKey,
    required this.onSuccess,
    required this.onError,
    required this.errorStateKey,
    this.optimisticState,
    required this.rollbackOnError,
    required this.rollbackId,
    required this.targetBinding,
    required this.encType,
    required this.mobileTransport,
    required this.grpcPath,
    required this.endpointOrigin,
    required this.timeoutMs,
    required this.responseMode,
    required this.method,
    this.urlExpr,
    this.paramsExpr,
    this.headersExpr,
    this.bodyExpr,
    required this.responseBinding,
    required this.httpErrorsSucceed,
    required this.responseAsText,
    required this.auth,
  });

  final String url;
  final Map<String, ClientLiteralValue> params;
  final String targetStateKey;
  final List<ClientCommand> onSuccess;
  final List<ClientCommand> onError;
  final String errorStateKey;
  final ClientExpr? optimisticState;
  final bool rollbackOnError;
  final String rollbackId;
  final String targetBinding;
  final int encType;
  final int mobileTransport;
  final String grpcPath;
  final String endpointOrigin;
  final int timeoutMs;
  final int responseMode;
  final int method;
  final ClientExpr? urlExpr;
  final ClientExpr? paramsExpr;
  final ClientExpr? headersExpr;
  final ClientExpr? bodyExpr;
  final String responseBinding;
  final bool httpErrorsSucceed;
  final bool responseAsText;
  final int auth;
}

final class FetchResourceCommandPayload extends ClientCommandPayload {
  const FetchResourceCommandPayload({
    required this.resourceId,
    required this.url,
    required this.forceRefetch,
    this.urlExpr,
    required this.targetBinding,
    required this.onSuccess,
    required this.onError,
    required this.errorStateKey,
  });

  final String resourceId;
  final String url;
  final bool forceRefetch;
  final ClientExpr? urlExpr;
  final String targetBinding;
  final List<ClientCommand> onSuccess;
  final List<ClientCommand> onError;
  final String errorStateKey;
}

final class InvalidateResourcesCommandPayload extends ClientCommandPayload {
  const InvalidateResourcesCommandPayload({
    required this.tagPattern,
    this.tagPatternExpr,
  });

  final String tagPattern;
  final ClientExpr? tagPatternExpr;
}

final class FocusNodeCommandPayload extends ClientCommandPayload {
  const FocusNodeCommandPayload({
    required this.targetNodeId,
    required this.selectAll,
    this.targetNodeIdExpr,
  });

  final String targetNodeId;
  final bool selectAll;
  final ClientExpr? targetNodeIdExpr;
}

final class BlurNodeCommandPayload extends ClientCommandPayload {
  const BlurNodeCommandPayload({
    required this.targetNodeId,
    this.targetNodeIdExpr,
  });

  final String targetNodeId;
  final ClientExpr? targetNodeIdExpr;
}

final class ScrollIntoViewCommandPayload extends ClientCommandPayload {
  const ScrollIntoViewCommandPayload({
    required this.targetNodeId,
    required this.animated,
    required this.alignBlock,
    this.targetNodeIdExpr,
  });

  final String targetNodeId;
  final bool animated;
  final String alignBlock;
  final ClientExpr? targetNodeIdExpr;
}

final class ScrollNodeCommandPayload extends ClientCommandPayload {
  const ScrollNodeCommandPayload({
    required this.targetNodeId,
    required this.x,
    required this.y,
    required this.deltaX,
    required this.deltaY,
    required this.relative,
    required this.animated,
    this.itemIndex,
    this.itemIndexExpr,
    required this.align,
    required this.autoAdvanceIntervalMs,
    required this.autoAdvanceLoop,
    required this.autoAdvanceCancelOnInteraction,
    this.durationMs,
    this.targetNodeIdExpr,
    this.xExpr,
    this.yExpr,
  });

  final String targetNodeId;
  final double x;
  final double y;
  final double deltaX;
  final double deltaY;
  final bool relative;
  final bool animated;
  final int? itemIndex;
  final ClientExpr? itemIndexExpr;
  final String align;
  final int autoAdvanceIntervalMs;
  final bool autoAdvanceLoop;
  final bool autoAdvanceCancelOnInteraction;
  final int? durationMs;
  final ClientExpr? targetNodeIdExpr;
  final ClientExpr? xExpr;
  final ClientExpr? yExpr;
}

final class MediaControlCommandPayload extends ClientCommandPayload {
  const MediaControlCommandPayload({
    required this.targetNodeId,
    required this.command,
    required this.seekTimeSeconds,
    required this.muted,
    required this.volume,
    required this.playbackRate,
    this.targetNodeIdExpr,
    this.seekTimeSecondsExpr,
    this.mutedExpr,
    this.volumeExpr,
    this.playbackRateExpr,
  });

  final String targetNodeId;
  final int command;
  final double seekTimeSeconds;
  final bool muted;
  final double volume;
  final double playbackRate;
  final ClientExpr? targetNodeIdExpr;
  final ClientExpr? seekTimeSecondsExpr;
  final ClientExpr? mutedExpr;
  final ClientExpr? volumeExpr;
  final ClientExpr? playbackRateExpr;
}

final class DialogCommandPayload extends ClientCommandPayload {
  const DialogCommandPayload({
    this.dialogType,
    required this.targetNodeId,
    required this.open,
    required this.modal,
    required this.message,
    required this.title,
    required this.targetStateKey,
    required this.targetBinding,
    required this.confirmLabel,
    required this.cancelLabel,
    required this.onConfirm,
    required this.onCancel,
    required this.presentation,
    this.messageExpr,
    this.titleExpr,
  });

  final int? dialogType;
  final String targetNodeId;
  final bool open;
  final bool modal;
  final String message;
  final String title;
  final String targetStateKey;
  final String targetBinding;
  final String confirmLabel;
  final String cancelLabel;
  final List<ClientCommand> onConfirm;
  final List<ClientCommand> onCancel;
  final int presentation;
  final ClientExpr? messageExpr;
  final ClientExpr? titleExpr;
}

final class ToggleClassCommandPayload extends ClientCommandPayload {
  const ToggleClassCommandPayload({
    required this.targetNodeId,
    required this.className,
    this.toggle,
    this.targetNodeIdExpr,
    this.classNameExpr,
  });

  final String targetNodeId;
  final String className;
  final bool? toggle;
  final ClientExpr? targetNodeIdExpr;
  final ClientExpr? classNameExpr;
}

final class SetMetadataCommandPayload extends ClientCommandPayload {
  const SetMetadataCommandPayload({required this.title, this.titleExpr});
  final String title;
  final ClientExpr? titleExpr;
}

final class HapticCommandPayload extends ClientCommandPayload {
  const HapticCommandPayload({
    required this.pattern,
    required this.durationMs,
    required this.intensity,
  });

  final int pattern;
  final int durationMs;
  final double intensity;
}

final class ClipboardCommandPayload extends ClientCommandPayload {
  const ClipboardCommandPayload({
    required this.action,
    required this.text,
    required this.targetStateKey,
    required this.targetBinding,
    this.textExpr,
    required this.onSuccess,
    required this.onError,
    required this.errorStateKey,
  });

  final int action;
  final String text;
  final String targetStateKey;
  final String targetBinding;
  final ClientExpr? textExpr;
  final List<ClientCommand> onSuccess;
  final List<ClientCommand> onError;
  final String errorStateKey;
}

/// One file entry carried on `ShareParams.files`.
final class ShareFilePayload {
  const ShareFilePayload({
    required this.filename,
    required this.mimeType,
    required this.data,
    required this.url,
    this.filenameExpr,
    this.mimeTypeExpr,
    this.dataExpr,
    this.urlExpr,
  });

  final String filename;
  final String mimeType;
  final Uint8List data;
  final String url;
  final ClientExpr? filenameExpr;
  final ClientExpr? mimeTypeExpr;
  final ClientExpr? dataExpr;
  final ClientExpr? urlExpr;
}

final class ShareCommandPayload extends ClientCommandPayload {
  const ShareCommandPayload({
    required this.title,
    required this.text,
    required this.url,
    required this.filesStateKey,
    this.titleExpr,
    this.textExpr,
    this.urlExpr,
    this.filesStateKeyExpr,
    this.files = const <ShareFilePayload>[],
    this.blobId = '',
  });

  final String title;
  final String text;
  final String url;
  final String filesStateKey;
  final ClientExpr? titleExpr;
  final ClientExpr? textExpr;
  final ClientExpr? urlExpr;
  final ClientExpr? filesStateKeyExpr;
  final List<ShareFilePayload> files;
  final String blobId;

  /// Optional chooser dialog title (`ShareParams.dialog_title`).
  String get dialogTitle => filesStateKey;

  /// Optional CEL expression for chooser dialog title (`ShareParams.dialog_title_expr`).
  ClientExpr? get dialogTitleExpr => filesStateKeyExpr;
}

final class CameraCommandPayload extends ClientCommandPayload {
  const CameraCommandPayload({
    required this.action,
    required this.targetStateKey,
    required this.facing,
    required this.quality,
    required this.allowEditing,
    required this.targetBinding,
    required this.onSuccess,
    required this.onError,
    required this.errorStateKey,
  });

  final int action;
  final String targetStateKey;
  final int facing;
  final double quality;
  final bool allowEditing;
  final String targetBinding;
  final List<ClientCommand> onSuccess;
  final List<ClientCommand> onError;
  final String errorStateKey;
}

final class SerializeFormCommandPayload extends ClientCommandPayload {
  const SerializeFormCommandPayload({
    required this.formNodeId,
    required this.targetBinding,
    required this.targetStateKey,
  });

  /// The form to serialize (empty: the implicit `default` form).
  final String formNodeId;

  /// The key receiving the JSON object (empty: `$form`).
  final String targetBinding;

  /// An additional key receiving a copy of the JSON object.
  final String targetStateKey;
}

final class BatchCommandPayload extends ClientCommandPayload {
  const BatchCommandPayload({required this.commands});
  final List<ClientCommand> commands;
}

final class SetLocaleCommandPayload extends ClientCommandPayload {
  const SetLocaleCommandPayload({required this.locale, this.localeExpr});
  final String locale;
  final ClientExpr? localeExpr;
}

final class PatchEntitiesCommandPayload extends ClientCommandPayload {
  const PatchEntitiesCommandPayload({required this.rawBytes});
  final Uint8List rawBytes;
}

final class InvokeHostFunctionCommandPayload extends ClientCommandPayload {
  const InvokeHostFunctionCommandPayload({
    required this.functionId,
    required this.instanceId,
    required this.args,
    required this.payload,
    required this.payloadType,
    required this.passEvent,
  });

  final String functionId;
  final String instanceId;
  final Map<String, ClientExpr> args;
  final Uint8List payload;
  final String payloadType;
  final bool passEvent;
}

final class ConditionalCommandPayload extends ClientCommandPayload {
  const ConditionalCommandPayload({
    this.condition,
    required this.thenCommands,
    required this.elseCommands,
  });

  final ClientExpr? condition;
  final List<ClientCommand> thenCommands;
  final List<ClientCommand> elseCommands;
}

final class SetTimerCommandPayload extends ClientCommandPayload {
  const SetTimerCommandPayload({
    required this.timerId,
    this.timerIdExpr,
    required this.intervalMs,
    this.intervalMsExpr,
    required this.repeat,
    required this.commands,
  });

  final String timerId;
  final ClientExpr? timerIdExpr;
  final int intervalMs;
  final ClientExpr? intervalMsExpr;
  final bool repeat;
  final List<ClientCommand> commands;
}

final class CancelTimerCommandPayload extends ClientCommandPayload {
  const CancelTimerCommandPayload({required this.timerId, this.timerIdExpr});
  final String timerId;
  final ClientExpr? timerIdExpr;
}

final class ForEachCommandPayload extends ClientCommandPayload {
  const ForEachCommandPayload({
    this.listExpr,
    required this.itemBinding,
    required this.indexBinding,
    required this.commands,
  });

  final ClientExpr? listExpr;
  final String itemBinding;
  final String indexBinding;
  final List<ClientCommand> commands;
}

final class LetBindingEntry {
  const LetBindingEntry({required this.name, this.valueExpr});
  final String name;
  final ClientExpr? valueExpr;
}

final class LetCommandPayload extends ClientCommandPayload {
  const LetCommandPayload({required this.bindings, required this.commands});
  final List<LetBindingEntry> bindings;
  final List<ClientCommand> commands;
}

final class AuthCommandPayload extends ClientCommandPayload {
  const AuthCommandPayload({
    required this.op,
    required this.accountId,
    this.accountIdExpr,
    required this.loginHint,
    required this.onSuccess,
    required this.onError,
  });

  final int op;
  final String accountId;
  final ClientExpr? accountIdExpr;
  final String loginHint;
  final List<ClientCommand> onSuccess;
  final List<ClientCommand> onError;
}

/// `NotificationsParams` (`COMMAND_TYPE_NOTIFICATIONS`).
final class NotificationsCommandPayload extends ClientCommandPayload {
  const NotificationsCommandPayload({
    required this.op,
    required this.onSuccess,
    required this.onError,
  });

  /// `NotificationsParams.Op`: 0 = REQUEST_PERMISSION, 1 = REGISTER,
  /// 2 = UNREGISTER.
  final int op;
  final List<ClientCommand> onSuccess;
  final List<ClientCommand> onError;
}

List<ClientCommand> _readCommandList(UpbBinaryCursor c) {
  final count = c.readInt32();
  if (count <= 0) {
    return const <ClientCommand>[];
  }
  return List<ClientCommand>.generate(
    count,
    (_) => ClientCommand.read(c),
    growable: false,
  );
}

DialogCommandPayload _readDialogPayload(UpbBinaryCursor c) {
  final dialogType = c.readBool() ? c.readInt32() : null;
  final targetNodeId = c.readString();
  final open = c.readBool();
  final modal = c.readBool();
  final message = c.readString();
  final title = c.readString();
  final targetStateKey = c.readString();
  final targetBinding = c.readString();
  final confirmLabel = c.readString();
  final cancelLabel = c.readString();
  final onConfirm = _readCommandList(c);
  final onCancel = _readCommandList(c);
  final presentation = c.readInt32();
  final messageExpr = ClientExpr.readNullable(c);
  final titleExpr = ClientExpr.readNullable(c);
  return DialogCommandPayload(
    dialogType: dialogType,
    targetNodeId: targetNodeId,
    open: open,
    modal: modal,
    message: message,
    title: title,
    targetStateKey: targetStateKey,
    targetBinding: targetBinding,
    confirmLabel: confirmLabel,
    cancelLabel: cancelLabel,
    onConfirm: onConfirm,
    onCancel: onCancel,
    presentation: presentation,
    messageExpr: messageExpr,
    titleExpr: titleExpr,
  );
}

ClipboardCommandPayload _readClipboardPayload(UpbBinaryCursor c) {
  final action = c.readInt32();
  final text = c.readString();
  final targetStateKey = c.readString();
  final targetBinding = c.readString();
  final textExpr = ClientExpr.readNullable(c);
  final onSuccess = _readCommandList(c);
  final onError = _readCommandList(c);
  final errorStateKey = c.readString();
  return ClipboardCommandPayload(
    action: action,
    text: text,
    targetStateKey: targetStateKey,
    targetBinding: targetBinding,
    textExpr: textExpr,
    onSuccess: onSuccess,
    onError: onError,
    errorStateKey: errorStateKey,
  );
}

HapticCommandPayload _readHapticPayload(UpbBinaryCursor c) =>
    HapticCommandPayload(
      pattern: c.readInt32(),
      durationMs: c.readInt32(),
      intensity: c.readFloat32(),
    );

ShareFilePayload _readShareFilePayload(UpbBinaryCursor c) => ShareFilePayload(
  filename: c.readString(),
  mimeType: c.readString(),
  data: c.readBytes(),
  url: c.readString(),
  filenameExpr: ClientExpr.readNullable(c),
  mimeTypeExpr: ClientExpr.readNullable(c),
  dataExpr: ClientExpr.readNullable(c),
  urlExpr: ClientExpr.readNullable(c),
);

ShareCommandPayload _readSharePayload(UpbBinaryCursor c) {
  final title = c.readString();
  final text = c.readString();
  final url = c.readString();
  final dialogTitle = c.readString();
  final titleExpr = ClientExpr.readNullable(c);
  final textExpr = ClientExpr.readNullable(c);
  final urlExpr = ClientExpr.readNullable(c);
  final dialogTitleExpr = ClientExpr.readNullable(c);
  final fileCount = c.readInt32();
  final files = fileCount <= 0
      ? const <ShareFilePayload>[]
      : List<ShareFilePayload>.generate(
          fileCount,
          (_) => _readShareFilePayload(c),
        );
  final blobId = c.readString();
  return ShareCommandPayload(
    title: title,
    text: text,
    url: url,
    filesStateKey: dialogTitle,
    titleExpr: titleExpr,
    textExpr: textExpr,
    urlExpr: urlExpr,
    filesStateKeyExpr: dialogTitleExpr,
    files: files,
    blobId: blobId,
  );
}

CameraCommandPayload _readCameraPayload(UpbBinaryCursor c) =>
    CameraCommandPayload(
      action: c.readInt32(),
      targetStateKey: c.readString(),
      facing: c.readInt32(),
      quality: c.readFloat32(),
      allowEditing: c.readBool(),
      targetBinding: c.readString(),
      onSuccess: _readCommandList(c),
      onError: _readCommandList(c),
      errorStateKey: c.readString(),
    );

FocusNodeCommandPayload _readFocusPayload(UpbBinaryCursor c) =>
    FocusNodeCommandPayload(
      targetNodeId: c.readString(),
      selectAll: c.readBool(),
      targetNodeIdExpr: ClientExpr.readNullable(c),
    );

ScrollIntoViewCommandPayload _readScrollIntoViewPayload(UpbBinaryCursor c) =>
    ScrollIntoViewCommandPayload(
      targetNodeId: c.readString(),
      animated: c.readBool(),
      alignBlock: c.readString(),
      targetNodeIdExpr: ClientExpr.readNullable(c),
    );

SetLocaleCommandPayload _readSetLocalePayload(UpbBinaryCursor c) =>
    SetLocaleCommandPayload(
      locale: c.readString(),
      localeExpr: ClientExpr.readNullable(c),
    );

/// Decoded `Command` message from `cursor_codec::write_command`.
final class ClientCommand {
  const ClientCommand({
    required this.commandType,
    required this.payloadTag,
    required this.payload,
    required this.once,
    this.onceKey,
  });

  factory ClientCommand.read(UpbBinaryCursor c) {
    final commandType = c.readInt32();
    final payloadTag = c.readByte();
    final payload = switch (payloadTag) {
      1 => SetStateCommandPayload(
        key: c.readString(),
        value: c.readBool() ? ClientLiteralValue.read(c) : null,
        valueExpr: ClientExpr.readNullable(c),
        keyExpr: ClientExpr.readNullable(c),
      ),
      2 => ToggleStateCommandPayload(key: c.readString()),
      3 => NavigateCommandPayload(
        screenId: c.readString(),
        screenIdExpr: ClientExpr.readNullable(c),
        replace: c.readBool(),
        historyDelta: c.readInt32(),
        prefetchStrategy: c.readInt32(),
        transition: c.readInt32(),
      ),
      4 => DelayedCommandPayload(
        delayMs: c.readInt32(),
        command: c.readBool() ? ClientCommand.read(c) : null,
        delayMsExpr: ClientExpr.readNullable(c),
      ),
      5 => ParallelCommandPayload(
        commands: _readCommandList(c),
        onSuccess: _readCommandList(c),
        onError: _readCommandList(c),
        errorStateKey: c.readString(),
      ),
      6 => _readServerActionPayload(c),
      7 => FetchResourceCommandPayload(
        resourceId: c.readString(),
        url: c.readString(),
        forceRefetch: c.readBool(),
        urlExpr: ClientExpr.readNullable(c),
        targetBinding: c.readString(),
        onSuccess: _readCommandList(c),
        onError: _readCommandList(c),
        errorStateKey: c.readString(),
      ),
      8 => InvalidateResourcesCommandPayload(
        tagPattern: c.readString(),
        tagPatternExpr: ClientExpr.readNullable(c),
      ),
      9 => _readFocusPayload(c),
      10 => BlurNodeCommandPayload(
        targetNodeId: c.readString(),
        targetNodeIdExpr: ClientExpr.readNullable(c),
      ),
      11 => _readScrollIntoViewPayload(c),
      12 => ScrollNodeCommandPayload(
        targetNodeId: c.readString(),
        x: c.readFloat32(),
        y: c.readFloat32(),
        deltaX: c.readFloat32(),
        deltaY: c.readFloat32(),
        relative: c.readBool(),
        animated: c.readBool(),
        itemIndex: c.readBool() ? c.readInt32() : null,
        itemIndexExpr: ClientExpr.readNullable(c),
        align: c.readString(),
        autoAdvanceIntervalMs: c.readInt32(),
        autoAdvanceLoop: c.readBool(),
        autoAdvanceCancelOnInteraction: c.readBool(),
        durationMs: c.readBool() ? c.readInt32() : null,
        targetNodeIdExpr: ClientExpr.readNullable(c),
        xExpr: ClientExpr.readNullable(c),
        yExpr: ClientExpr.readNullable(c),
      ),
      13 => MediaControlCommandPayload(
        targetNodeId: c.readString(),
        command: c.readInt32(),
        seekTimeSeconds: c.readFloat32(),
        muted: c.readBool(),
        volume: c.readFloat32(),
        playbackRate: c.readFloat32(),
        targetNodeIdExpr: ClientExpr.readNullable(c),
        seekTimeSecondsExpr: ClientExpr.readNullable(c),
        mutedExpr: ClientExpr.readNullable(c),
        volumeExpr: ClientExpr.readNullable(c),
        playbackRateExpr: ClientExpr.readNullable(c),
      ),
      14 => _readDialogPayload(c),
      15 => ToggleClassCommandPayload(
        targetNodeId: c.readString(),
        className: c.readString(),
        toggle: c.readBool() ? c.readBool() : null,
        targetNodeIdExpr: ClientExpr.readNullable(c),
        classNameExpr: ClientExpr.readNullable(c),
      ),
      16 => SetMetadataCommandPayload(
        title: c.readString(),
        titleExpr: ClientExpr.readNullable(c),
      ),
      17 => _readHapticPayload(c),
      18 => _readClipboardPayload(c),
      19 => _readSharePayload(c),
      20 => _readCameraPayload(c),
      21 => SerializeFormCommandPayload(
        formNodeId: c.readString(),
        targetBinding: c.readString(),
        targetStateKey: c.readString(),
      ),
      22 => BatchCommandPayload(commands: _readCommandList(c)),
      23 => _readSetLocalePayload(c),
      24 => PatchEntitiesCommandPayload(rawBytes: c.readBytes()),
      25 => _readInvokeHostFunctionPayload(c),
      26 => ConditionalCommandPayload(
        condition: ClientExpr.readNullable(c),
        thenCommands: _readCommandList(c),
        elseCommands: _readCommandList(c),
      ),
      27 => SetTimerCommandPayload(
        timerId: c.readString(),
        timerIdExpr: ClientExpr.readNullable(c),
        intervalMs: c.readInt32(),
        intervalMsExpr: ClientExpr.readNullable(c),
        repeat: c.readBool(),
        commands: _readCommandList(c),
      ),
      28 => CancelTimerCommandPayload(
        timerId: c.readString(),
        timerIdExpr: ClientExpr.readNullable(c),
      ),
      29 => ForEachCommandPayload(
        listExpr: ClientExpr.readNullable(c),
        itemBinding: c.readString(),
        indexBinding: c.readString(),
        commands: _readCommandList(c),
      ),
      30 => _readLetPayload(c),
      31 => AuthCommandPayload(
        op: c.readInt32(),
        accountId: c.readString(),
        accountIdExpr: ClientExpr.readNullable(c),
        loginHint: c.readString(),
        onSuccess: _readCommandList(c),
        onError: _readCommandList(c),
      ),
      32 => NotificationsCommandPayload(
        op: c.readInt32(),
        onSuccess: _readCommandList(c),
        onError: _readCommandList(c),
      ),
      _ => const EmptyCommandPayload(),
    };
    final once = c.readBool();
    final onceKey = ClientExpr.readNullable(c);
    return ClientCommand(
      commandType: commandType,
      payloadTag: payloadTag,
      payload: payload,
      once: once,
      onceKey: onceKey,
    );
  }

  static ClientCommand? fromProtoBytes(Uint8List bytes) {
    final cursorBytes = protoBytesToCursor(ProtoCursorKind.command, bytes);
    if (cursorBytes == null) {
      return null;
    }
    return ClientCommand.read(UpbBinaryCursor(cursorBytes));
  }

  static List<ClientCommand> listFromCursorBytes(Uint8List cursorBytes) {
    if (cursorBytes.isEmpty) {
      return const <ClientCommand>[];
    }
    return _readCommandList(UpbBinaryCursor(cursorBytes));
  }

  final int commandType;
  final int payloadTag;
  final ClientCommandPayload payload;
  final bool once;
  final ClientExpr? onceKey;
}

ServerActionCommandPayload _readServerActionPayload(UpbBinaryCursor c) {
  final url = c.readString();
  final paramCount = c.readInt32();
  final params = <String, ClientLiteralValue>{};
  for (var i = 0; i < paramCount; i++) {
    final k = c.readString();
    params[k] = ClientLiteralValue.read(c);
  }
  final targetStateKey = c.readString();
  final onSuccess = _readCommandList(c);
  final onError = _readCommandList(c);
  final errorStateKey = c.readString();
  final optimisticState = ClientExpr.readNullable(c);
  final rollbackOnError = c.readBool();
  final rollbackId = c.readString();
  final targetBinding = c.readString();
  final encType = c.readInt32();
  final mobileTransport = c.readInt32();
  final grpcPath = c.readString();
  final endpointOrigin = c.readString();
  final timeoutMs = c.readInt32();
  final responseMode = c.readInt32();
  final method = c.readInt32();
  final urlExpr = ClientExpr.readNullable(c);
  final paramsExpr = ClientExpr.readNullable(c);
  final headersExpr = ClientExpr.readNullable(c);
  final bodyExpr = ClientExpr.readNullable(c);
  final responseBinding = c.readString();
  final httpErrorsSucceed = c.readBool();
  final responseAsText = c.readBool();
  final auth = c.readInt32();
  return ServerActionCommandPayload(
    url: url,
    params: Map<String, ClientLiteralValue>.unmodifiable(params),
    targetStateKey: targetStateKey,
    onSuccess: onSuccess,
    onError: onError,
    errorStateKey: errorStateKey,
    optimisticState: optimisticState,
    rollbackOnError: rollbackOnError,
    rollbackId: rollbackId,
    targetBinding: targetBinding,
    encType: encType,
    mobileTransport: mobileTransport,
    grpcPath: grpcPath,
    endpointOrigin: endpointOrigin,
    timeoutMs: timeoutMs,
    responseMode: responseMode,
    method: method,
    urlExpr: urlExpr,
    paramsExpr: paramsExpr,
    headersExpr: headersExpr,
    bodyExpr: bodyExpr,
    responseBinding: responseBinding,
    httpErrorsSucceed: httpErrorsSucceed,
    responseAsText: responseAsText,
    auth: auth,
  );
}

InvokeHostFunctionCommandPayload _readInvokeHostFunctionPayload(
  UpbBinaryCursor c,
) {
  final functionId = c.readString();
  final instanceId = c.readString();
  final argCount = c.readInt32();
  final args = <String, ClientExpr>{};
  for (var i = 0; i < argCount; i++) {
    final k = c.readString();
    args[k] = ClientExpr.read(c);
  }
  final payload = c.readBytes();
  final payloadType = c.readString();
  final passEvent = c.readBool();
  return InvokeHostFunctionCommandPayload(
    functionId: functionId,
    instanceId: instanceId,
    args: Map<String, ClientExpr>.unmodifiable(args),
    payload: payload,
    payloadType: payloadType,
    passEvent: passEvent,
  );
}

LetCommandPayload _readLetPayload(UpbBinaryCursor c) {
  final count = c.readInt32();
  final bindings = count <= 0
      ? const <LetBindingEntry>[]
      : List<LetBindingEntry>.generate(
          count,
          (_) => LetBindingEntry(
            name: c.readString(),
            valueExpr: ClientExpr.readNullable(c),
          ),
          growable: false,
        );
  final commands = _readCommandList(c);
  return LetCommandPayload(bindings: bindings, commands: commands);
}

/// Decoded `Action` from `cursor_codec::write_action`.
final class ClientAction {
  const ClientAction({
    required this.trigger,
    required this.scriptPayload,
    required this.commands,
    required this.debounceMs,
    required this.throttleMs,
    this.commandsRef,
    required this.rowScope,
    required this.once,
    required this.intersectionRatio,
    required this.intersectionDirection,
    required this.dwellMs,
    this.intersectionExitRatio,
    this.onceKey,
    required this.visibilityGroup,
  });

  factory ClientAction.read(UpbBinaryCursor c) {
    final trigger = c.readString();
    final scriptPayload = c.readString();
    final commands = _readCommandList(c);
    final debounceMs = c.readInt32();
    final throttleMs = c.readInt32();
    final commandsRef = ClientExpr.readNullable(c);
    final rowScope = c.readBytes();
    final once = c.readBool();
    final intersectionRatio = c.readFloat32();
    final intersectionDirection = c.readInt32();
    final dwellMs = c.readInt32();
    final rawExit = c.readFloat32();
    final intersectionExitRatio = rawExit >= 0.0 ? rawExit : null;
    final onceKey = ClientExpr.readNullable(c);
    final visibilityGroup = c.readString();
    return ClientAction(
      trigger: trigger,
      scriptPayload: scriptPayload,
      commands: commands,
      debounceMs: debounceMs,
      throttleMs: throttleMs,
      commandsRef: commandsRef,
      rowScope: rowScope,
      once: once,
      intersectionRatio: intersectionRatio,
      intersectionDirection: intersectionDirection,
      dwellMs: dwellMs,
      intersectionExitRatio: intersectionExitRatio,
      onceKey: onceKey,
      visibilityGroup: visibilityGroup,
    );
  }

  static ClientAction? fromProtoBytes(Uint8List bytes) {
    final cursorBytes = protoBytesToCursor(ProtoCursorKind.action, bytes);
    if (cursorBytes == null) {
      return null;
    }
    return ClientAction.read(UpbBinaryCursor(cursorBytes));
  }

  final String trigger;
  final String scriptPayload;
  final List<ClientCommand> commands;
  final int debounceMs;
  final int throttleMs;
  final ClientExpr? commandsRef;
  final Uint8List rowScope;
  final bool once;
  final double intersectionRatio;
  final int intersectionDirection;
  final int dwellMs;
  final double? intersectionExitRatio;
  final ClientExpr? onceKey;
  final String visibilityGroup;

  /// Whether this action carries both lowered `commands` (or `commandsRef`) and
  /// `scriptPayload`; native clients execute `commands` and log a warning.
  bool get isDualEncoded =>
      scriptPayload.isNotEmpty && (commands.isNotEmpty || commandsRef != null);
}

/// Decoded `ShellNavigationCommand` from `c_aether_router_poll_commands`.
final class ClientShellNavigationCommand {
  const ClientShellNavigationCommand({
    required this.kind,
    required this.path,
    required this.layoutBytes,
    required this.transition,
  });

  static List<ClientShellNavigationCommand> listFromCursorBytes(
    Uint8List cursorBytes,
  ) {
    if (cursorBytes.isEmpty) {
      return const <ClientShellNavigationCommand>[];
    }
    final c = UpbBinaryCursor(cursorBytes);
    final count = c.readInt32();
    if (count <= 0) {
      return const <ClientShellNavigationCommand>[];
    }
    return List<ClientShellNavigationCommand>.generate(
      count,
      (_) => ClientShellNavigationCommand(
        kind: c.readString(),
        path: c.readString(),
        layoutBytes: c.readBytes(),
        transition: c.readInt32(),
      ),
      growable: false,
    );
  }

  final String kind;
  final String path;
  final Uint8List layoutBytes;
  final int transition;
}

/// One `HttpFetchRequest.secret_headers` entry decoded from `cursor_codec`.
final class ClientSecretHeaderRef {
  const ClientSecretHeaderRef({
    required this.headerName,
    required this.secretKey,
    required this.prefix,
  });

  final String headerName;
  final String secretKey;
  final String prefix;
}

/// One `HttpFetchRequest.body_multipart` part decoded from `cursor_codec`.
final class ClientMultipartPart {
  const ClientMultipartPart({
    required this.name,
    this.value = '',
    this.blobId = '',
    this.filename = '',
  });

  final String name;
  final String value;
  final String blobId;
  final String filename;
}

/// One `HttpFetchRequest.body_blob_substitutions` entry decoded from `cursor_codec`.
final class ClientBlobSubstitution {
  const ClientBlobSubstitution({
    required this.placeholder,
    required this.blobId,
    required this.encoding,
  });

  final String placeholder;
  final String blobId;
  final String encoding;
}

/// Decoded `PluginCall` from `cursor_codec::write_plugin_call`.
final class ClientPluginCall {
  const ClientPluginCall({
    required this.callbackId,
    required this.requestTag,
    this.path,
    this.transition,
    this.url,
    this.camera,
    this.biometricReason,
    this.timerDelayMs,
    this.timerId,
    this.httpMethod,
    this.httpHeaders,
    this.httpBody,
    this.httpTimeoutMs,
    this.httpMaxBytes,
    this.httpRequestId,
    this.httpCacheMode,
    this.httpSecretHeaders,
    this.httpResponseType,
    this.httpBodyBlobId,
    this.httpBodyMultipart,
    this.httpBodyBlobSubstitutions,
    this.clipboard,
    this.dialog,
    this.haptic,
    this.share,
    this.focus,
    this.filePickerMimeTypes,
    this.filePickerMultiple,
    this.filePickerReturnHandles,
    this.nodeMethodTargetId,
    this.nodeMethodKind,
    this.scrollIntoView,
    this.setLocale,
    this.sseSubscriptionId,
    this.sseChannels,
    this.sseEndpoint,
    this.sseNoReconnect,
    this.hostFunctionId,
    this.hostArgsJson,
    this.locationSearch,
    this.locationHash,
    this.locationStateJson,
    this.locationHasTitle,
    this.locationTitle,
    this.locationReplace,
    this.locationSubscriptionId,
    this.secureStorageKey,
    this.secureStorageValue,
    this.secureStorageAllowedHosts,
    this.blobId,
  });

  factory ClientPluginCall.read(UpbBinaryCursor c) {
    final callbackId = c.readString();
    final tag = c.readByte();
    switch (tag) {
      case 2:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          path: c.readString(),
          transition: c.readInt32(),
        );
      case 3:
      case 4:
      case 5:
      case 8:
        return ClientPluginCall(callbackId: callbackId, requestTag: tag);
      case 6:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          url: c.readString(),
        );
      case 7:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          camera: _readCameraPayload(c),
        );
      case 9:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          biometricReason: c.readString(),
        );
      case 10:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          timerDelayMs: c.readInt64(),
        );
      case 11:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          timerId: c.readString(),
        );
      case 12:
        final url = c.readString();
        final method = c.readString();
        final headerCount = c.readInt32();
        final headers = <String, String>{};
        for (var i = 0; i < headerCount; i++) {
          final k = c.readString();
          headers[k] = c.readString();
        }
        final body = c.readString();
        final timeoutMs = c.readInt32();
        final maxBytes = c.readInt32();
        final requestId = c.readString();
        final cacheMode = c.readString();
        final secretCount = c.readInt32();
        if (secretCount < 0 || secretCount > c.remaining ~/ 12) {
          throw FormatException('Invalid secretHeaders count: $secretCount');
        }
        final secretHeaders = <ClientSecretHeaderRef>[];
        for (var i = 0; i < secretCount; i++) {
          secretHeaders.add(
            ClientSecretHeaderRef(
              headerName: c.readString(),
              secretKey: c.readString(),
              prefix: c.readString(),
            ),
          );
        }
        final responseType = c.readString();
        final bodyBlobId = c.readString();
        final multipartCount = c.readInt32();
        if (multipartCount < 0 || multipartCount > c.remaining ~/ 16) {
          throw FormatException('Invalid bodyMultipart count: $multipartCount');
        }
        final bodyMultipart = <ClientMultipartPart>[];
        for (var i = 0; i < multipartCount; i++) {
          bodyMultipart.add(
            ClientMultipartPart(
              name: c.readString(),
              value: c.readString(),
              blobId: c.readString(),
              filename: c.readString(),
            ),
          );
        }
        final subCount = c.readInt32();
        if (subCount < 0 || subCount > c.remaining ~/ 12) {
          throw FormatException(
            'Invalid bodyBlobSubstitutions count: $subCount',
          );
        }
        final bodyBlobSubs = <ClientBlobSubstitution>[];
        for (var i = 0; i < subCount; i++) {
          bodyBlobSubs.add(
            ClientBlobSubstitution(
              placeholder: c.readString(),
              blobId: c.readString(),
              encoding: c.readString(),
            ),
          );
        }
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          url: url,
          httpMethod: method,
          httpHeaders: Map<String, String>.unmodifiable(headers),
          httpBody: body,
          httpTimeoutMs: timeoutMs,
          httpMaxBytes: maxBytes,
          httpRequestId: requestId,
          httpCacheMode: cacheMode,
          httpSecretHeaders: secretHeaders.isEmpty
              ? null
              : List<ClientSecretHeaderRef>.unmodifiable(secretHeaders),
          httpResponseType: responseType,
          httpBodyBlobId: bodyBlobId,
          httpBodyMultipart: bodyMultipart.isEmpty
              ? null
              : List<ClientMultipartPart>.unmodifiable(bodyMultipart),
          httpBodyBlobSubstitutions: bodyBlobSubs.isEmpty
              ? null
              : List<ClientBlobSubstitution>.unmodifiable(bodyBlobSubs),
        );
      case 13:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          clipboard: _readClipboardPayload(c),
        );
      case 14:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          dialog: _readDialogPayload(c),
        );
      case 15:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          haptic: _readHapticPayload(c),
        );
      case 16:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          share: _readSharePayload(c),
        );
      case 17:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          focus: _readFocusPayload(c),
        );
      case 18:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          filePickerMimeTypes: c.readStringList(),
          filePickerMultiple: c.readBool(),
          filePickerReturnHandles: c.readBool(),
        );
      case 19:
        final targetId = c.readString();
        final kind = c.readInt32();
        final siv = c.readBool() ? _readScrollIntoViewPayload(c) : null;
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          nodeMethodTargetId: targetId,
          nodeMethodKind: kind,
          scrollIntoView: siv,
        );
      case 20:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          setLocale: _readSetLocalePayload(c),
        );
      case 21:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          sseSubscriptionId: c.readString(),
          sseChannels: c.readStringList(),
          sseEndpoint: c.readString(),
          sseNoReconnect: c.readBool(),
        );
      case 22:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          sseSubscriptionId: c.readString(),
        );
      case 23:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          hostFunctionId: c.readString(),
          hostArgsJson: c.readString(),
        );
      case 24:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          httpRequestId: c.readString(),
        );
      case 25:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          path: c.readString(),
          transition: c.readInt32(),
        );
      case 26:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          locationSearch: c.readString(),
          locationHash: c.readString(),
          locationStateJson: c.readString(),
          locationHasTitle: c.readBool(),
          locationTitle: c.readString(),
          locationReplace: c.readBool(),
        );
      case 27:
      case 28:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          locationSubscriptionId: c.readString(),
        );
      case 29:
        final key = c.readString();
        final value = c.readString();
        final hostCount = c.readInt32();
        final hosts = <String>[];
        for (var i = 0; i < hostCount; i++) {
          hosts.add(c.readString());
        }
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          secureStorageKey: key,
          secureStorageValue: value,
          secureStorageAllowedHosts: List<String>.unmodifiable(hosts),
        );
      case 30:
      case 31:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          secureStorageKey: c.readString(),
        );
      case 32:
      case 33:
      case 34:
        return ClientPluginCall(
          callbackId: callbackId,
          requestTag: tag,
          blobId: c.readString(),
        );
      default:
        return ClientPluginCall(callbackId: callbackId, requestTag: tag);
    }
  }

  final String callbackId;
  final int requestTag;
  final String? path;
  final int? transition;
  final String? url;
  final CameraCommandPayload? camera;
  final String? biometricReason;
  final int? timerDelayMs;
  final String? timerId;
  final String? httpMethod;
  final Map<String, String>? httpHeaders;
  final String? httpBody;
  final int? httpTimeoutMs;
  final int? httpMaxBytes;
  final String? httpRequestId;
  final String? httpCacheMode;
  final List<ClientSecretHeaderRef>? httpSecretHeaders;
  final String? httpResponseType;
  final String? httpBodyBlobId;
  final List<ClientMultipartPart>? httpBodyMultipart;
  final List<ClientBlobSubstitution>? httpBodyBlobSubstitutions;
  final ClipboardCommandPayload? clipboard;
  final DialogCommandPayload? dialog;
  final HapticCommandPayload? haptic;
  final ShareCommandPayload? share;
  final FocusNodeCommandPayload? focus;
  final List<String>? filePickerMimeTypes;
  final bool? filePickerMultiple;
  final bool? filePickerReturnHandles;
  final String? nodeMethodTargetId;
  final int? nodeMethodKind;
  final ScrollIntoViewCommandPayload? scrollIntoView;
  final SetLocaleCommandPayload? setLocale;
  final String? sseSubscriptionId;
  final List<String>? sseChannels;
  final String? sseEndpoint;
  final bool? sseNoReconnect;
  final String? hostFunctionId;
  final String? hostArgsJson;
  final String? locationSearch;
  final String? locationHash;
  final String? locationStateJson;
  final bool? locationHasTitle;
  final String? locationTitle;
  final bool? locationReplace;
  final String? locationSubscriptionId;
  final String? secureStorageKey;
  final String? secureStorageValue;
  final List<String>? secureStorageAllowedHosts;
  final String? blobId;
}

/// Decoded `ScriptExecutionResponse` from `c_aether_aot_evaluate_script_sandboxed`
/// or `c_aether_proto_to_cursor(scriptExecutionResponse)`.
final class ClientScriptExecutionResponse {
  const ClientScriptExecutionResponse({
    required this.result,
    required this.error,
    required this.pluginCalls,
  });

  factory ClientScriptExecutionResponse.read(UpbBinaryCursor c) {
    final result = c.readString();
    final error = c.readString();
    final count = c.readInt32();
    final calls = count <= 0
        ? const <ClientPluginCall>[]
        : List<ClientPluginCall>.generate(
            count,
            (_) => ClientPluginCall.read(c),
            growable: false,
          );
    return ClientScriptExecutionResponse(
      result: result,
      error: error,
      pluginCalls: calls,
    );
  }

  static ClientScriptExecutionResponse? fromProtoBytes(Uint8List bytes) {
    final cursorBytes = protoBytesToCursor(
      ProtoCursorKind.scriptExecutionResponse,
      bytes,
    );
    if (cursorBytes == null) {
      return null;
    }
    return ClientScriptExecutionResponse.read(UpbBinaryCursor(cursorBytes));
  }

  final String result;
  final String error;
  final List<ClientPluginCall> pluginCalls;
}

/// Interactive region from `SvgElement.hit_regions` (`STATE_SEMANTICS.md` §16.1):
/// bounds, plus an optional exact outline.
final class ClientSvgHitRegion {
  const ClientSvgHitRegion({
    required this.id,
    required this.kind,
    required this.label,
    required this.x,
    required this.y,
    required this.width,
    required this.height,
    required this.callback,
    required this.tooltip,
    this.polygon = const <double>[],
    this.strokeSlop = 0,
    this.fromId = '',
    this.toId = '',
  });

  factory ClientSvgHitRegion.read(UpbBinaryCursor c) {
    final id = c.readString();
    final kind = c.readString();
    final label = c.readString();
    final x = c.readFloat32();
    final y = c.readFloat32();
    final width = c.readFloat32();
    final height = c.readFloat32();
    final callback = c.readString();
    final tooltip = c.readString();
    final strokeSlop = c.readFloat32();
    final count = c.readInt32();
    final polygon = count <= 0
        ? const <double>[]
        : List<double>.generate(count, (_) => c.readFloat32(), growable: false);
    final fromId = c.readString();
    final toId = c.readString();
    return ClientSvgHitRegion(
      id: id,
      kind: kind,
      label: label,
      x: x,
      y: y,
      width: width,
      height: height,
      callback: callback,
      tooltip: tooltip,
      polygon: polygon,
      strokeSlop: strokeSlop,
      fromId: fromId,
      toId: toId,
    );
  }

  final String id;
  final String kind;
  final String label;
  final double x;
  final double y;
  final double width;
  final double height;
  final String callback;
  final String tooltip;

  /// Optional exact outline `[x0, y0, x1, y1, ...]` inside the bounds.
  final List<double> polygon;

  /// When positive, [polygon] is an open polyline hit within this distance.
  final double strokeSlop;

  /// An edge's source id (`kind == 'edge'`); empty otherwise.
  final String fromId;

  /// An edge's target id.
  final String toId;

  /// The accessible name (§16.1): the label, else `from → to` for an edge,
  /// else the id.
  String get a11yName {
    if (label.isNotEmpty) return label;
    if (kind == 'edge' && fromId.isNotEmpty && toId.isNotEmpty) {
      return '$fromId → $toId';
    }
    return id;
  }
}

/// Static SVG element decoded from `proto_cursor::write_static_svg_element`.
final class ClientSvgElement {
  const ClientSvgElement({
    required this.elementType,
    required this.viewBox,
    this.preserveAspectRatio = '',
    required this.animate,
    required this.needsAe2dAttributes,
    this.x,
    this.y,
    this.width,
    this.height,
    this.rx,
    this.ry,
    this.cx,
    this.cy,
    this.r,
    this.x1,
    this.y1,
    this.x2,
    this.y2,
    this.d,
    this.points,
    this.fill,
    this.stroke,
    this.strokeWidth,
    this.hitRegions = const <ClientSvgHitRegion>[],
    required this.children,
  });

  factory ClientSvgElement.read(UpbBinaryCursor c) {
    final elementType = c.readInt32();
    final viewBox = c.readString();
    final preserveAspectRatio = c.readString();
    final animate = c.readBool();
    final needsAe2d = c.readBool();
    final x = ClientExpr.readNullable(c);
    final y = ClientExpr.readNullable(c);
    final width = ClientExpr.readNullable(c);
    final height = ClientExpr.readNullable(c);
    final rx = ClientExpr.readNullable(c);
    final ry = ClientExpr.readNullable(c);
    final cx = ClientExpr.readNullable(c);
    final cy = ClientExpr.readNullable(c);
    final r = ClientExpr.readNullable(c);
    final x1 = ClientExpr.readNullable(c);
    final y1 = ClientExpr.readNullable(c);
    final x2 = ClientExpr.readNullable(c);
    final y2 = ClientExpr.readNullable(c);
    final d = ClientExpr.readNullable(c);
    final points = ClientExpr.readNullable(c);
    final fill = ClientExpr.readNullable(c);
    final stroke = ClientExpr.readNullable(c);
    final strokeWidth = ClientExpr.readNullable(c);
    final hitRegionCount = c.readInt32();
    final hitRegions = hitRegionCount <= 0
        ? const <ClientSvgHitRegion>[]
        : List<ClientSvgHitRegion>.generate(
            hitRegionCount,
            (_) => ClientSvgHitRegion.read(c),
            growable: false,
          );
    final childCount = c.readInt32();
    final children = childCount <= 0
        ? const <ClientSvgElement>[]
        : List<ClientSvgElement>.generate(
            childCount,
            (_) => ClientSvgElement.read(c),
            growable: false,
          );
    return ClientSvgElement(
      elementType: elementType,
      viewBox: viewBox,
      preserveAspectRatio: preserveAspectRatio,
      animate: animate,
      needsAe2dAttributes: needsAe2d,
      x: x,
      y: y,
      width: width,
      height: height,
      rx: rx,
      ry: ry,
      cx: cx,
      cy: cy,
      r: r,
      x1: x1,
      y1: y1,
      x2: x2,
      y2: y2,
      d: d,
      points: points,
      fill: fill,
      stroke: stroke,
      strokeWidth: strokeWidth,
      hitRegions: hitRegions,
      children: children,
    );
  }

  final int elementType;
  final String viewBox;
  final String preserveAspectRatio;
  final bool animate;
  final bool needsAe2dAttributes;
  final ClientExpr? x;
  final ClientExpr? y;
  final ClientExpr? width;
  final ClientExpr? height;
  final ClientExpr? rx;
  final ClientExpr? ry;
  final ClientExpr? cx;
  final ClientExpr? cy;
  final ClientExpr? r;
  final ClientExpr? x1;
  final ClientExpr? y1;
  final ClientExpr? x2;
  final ClientExpr? y2;
  final ClientExpr? d;
  final ClientExpr? points;
  final ClientExpr? fill;
  final ClientExpr? stroke;
  final ClientExpr? strokeWidth;
  final List<ClientSvgHitRegion> hitRegions;
  final List<ClientSvgElement> children;
}

/// Decoded `<svg>` scene from `proto_cursor::write_svg_scene`.
final class ClientSvgScene {
  const ClientSvgScene({this.rootElement, required this.childElements});

  static ClientSvgScene? fromNodeProtoBytes(Uint8List nodeBytes) {
    final cursorBytes = protoBytesToCursor(ProtoCursorKind.svgScene, nodeBytes);
    if (cursorBytes == null) {
      return null;
    }
    final c = UpbBinaryCursor(cursorBytes);
    final root = c.readBool() ? ClientSvgElement.read(c) : null;
    final count = c.readInt32();
    final childElements = <ClientSvgElement>[];
    for (var i = 0; i < count; i++) {
      if (c.readBool()) {
        childElements.add(ClientSvgElement.read(c));
      }
    }
    return ClientSvgScene(
      rootElement: root,
      childElements: List<ClientSvgElement>.unmodifiable(childElements),
    );
  }

  final ClientSvgElement? rootElement;
  final List<ClientSvgElement> childElements;
}

/// Compact little-endian cursor writer matching `CursorReader` in
/// `core/src/cursor_codec.rs`.
final class UpbBinaryWriter {
  final BytesBuilder _builder = BytesBuilder(copy: false);

  /// Appends one unsigned byte.
  void writeUint8(int value) => _builder.addByte(value & 0xff);

  /// Appends one signed 32-bit little-endian integer.
  void writeInt32(int value) {
    final bd = ByteData(4)..setInt32(0, value, Endian.little);
    _builder.add(bd.buffer.asUint8List());
  }

  /// Appends a UTF-8 string preceded by its `i32` little-endian byte length.
  void writeString(String value) {
    final encoded = utf8.encode(value);
    writeInt32(encoded.length);
    if (encoded.isNotEmpty) {
      _builder.add(encoded);
    }
  }

  /// Returns the encoded cursor bytes.
  Uint8List takeBytes() => _builder.takeBytes();
}

/// Encodes `PluginResult` payloads in the `encode_plugin_result_from_cursor`
/// layout (`core/src/cursor_codec.rs`), matching Kotlin and Swift.
abstract final class ClientPluginResult {
  /// Encodes an error reply (`payload_tag = 2`).
  static Uint8List error(String callbackId, String message) {
    final w = UpbBinaryWriter()
      ..writeString(callbackId)
      ..writeUint8(2)
      ..writeString(message);
    return w.takeBytes();
  }

  /// Encodes a `PluginAck` reply (`payload_tag = 3`).
  static Uint8List ack(String callbackId, int status, [String detail = '']) {
    final w = UpbBinaryWriter()
      ..writeString(callbackId)
      ..writeUint8(3)
      ..writeInt32(status)
      ..writeString(detail);
    return w.takeBytes();
  }

  /// Encodes an `HttpFetchResponse` reply (`payload_tag = 4`).
  static Uint8List http(
    String callbackId,
    int status,
    String body, {
    Map<String, String> headers = const <String, String>{},
  }) {
    final w = UpbBinaryWriter()
      ..writeString(callbackId)
      ..writeUint8(4)
      ..writeInt32(status)
      ..writeString(body)
      ..writeInt32(headers.length);
    for (final entry in headers.entries) {
      w
        ..writeString(entry.key)
        ..writeString(entry.value);
    }
    return w.takeBytes();
  }

  /// Encodes a `PickedFiles` reply (`payload_tag = 9`).
  static Uint8List files(
    String callbackId,
    List<({String uri, String name})> picked,
  ) {
    final w = UpbBinaryWriter()
      ..writeString(callbackId)
      ..writeUint8(9)
      ..writeInt32(picked.length);
    for (final file in picked) {
      w
        ..writeString(file.uri)
        ..writeString(file.name);
    }
    return w.takeBytes();
  }

  /// Encodes a `HostInvokeResponse` reply (`payload_tag = 11`).
  static Uint8List hostInvoke(
    String callbackId, {
    String resultJson = '',
    bool handled = true,
  }) {
    final w = UpbBinaryWriter()
      ..writeString(callbackId)
      ..writeUint8(11)
      ..writeString(resultJson)
      ..writeUint8(handled ? 1 : 0);
    return w.takeBytes();
  }
}

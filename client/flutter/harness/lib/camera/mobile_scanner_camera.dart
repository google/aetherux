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

// The system camera for staged Flutter apps, built on `package:mobile_scanner`.
// `stage_flutter.py` adds the package to `pubspec.yaml` and points
// `system_camera.dart` here; builds without the package use the stub.

import 'dart:async';

import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/widgets.dart';
import 'package:mobile_scanner/mobile_scanner.dart' as ms;

/// Installs the system camera on [controller] unless the host installed its
/// own: `scan_qr` opens a full-screen scanner over [wrapWithSystemCamera]'s
/// child, and `CAMERA_VIEW` is a live `MobileScanner` preview.
void installSystemCamera(RuntimeController controller) {
  final dispatcher = controller.actionDispatcher;
  dispatcher.cameraHandler ??= _scan;
  controller.cameraViewAdapter ??= _viewfinder;
}

/// Hosts the full-screen scanner above [child].
Widget wrapWithSystemCamera(Widget child) => _SystemCameraHost(child: child);

typedef _CameraResult = ({bool ok, String value});

const _cancelled = 'Cancelled';
const _unavailable = 'CameraUnavailable';
const _permissionDenied = 'PermissionDenied';

/// One pending one-shot scan.
final class _ScanRequest {
  _ScanRequest({required this.front});

  final bool front;
  final Completer<_CameraResult> _done = Completer<_CameraResult>();

  Future<_CameraResult> get result => _done.future;

  void finish(_CameraResult result) {
    if (!_done.isCompleted) {
      _done.complete(result);
    }
  }
}

final ValueNotifier<_ScanRequest?> _pending = ValueNotifier<_ScanRequest?>(
  null,
);
int _mountedHosts = 0;

Future<_CameraResult> _scan(
  String action, {
  required String facing,
  required double quality,
  required bool allowEditing,
}) async {
  if (action != 'scan_qr' || _mountedHosts == 0) {
    return (ok: false, value: _unavailable);
  }
  // One scanner at a time, like every system picker.
  if (_pending.value != null) {
    return (ok: false, value: _unavailable);
  }
  final request = _ScanRequest(front: facing == 'front');
  _pending.value = request;
  try {
    return await request.result;
  } finally {
    if (identical(_pending.value, request)) {
      _pending.value = null;
    }
  }
}

final class _SystemCameraHost extends StatefulWidget {
  const _SystemCameraHost({required this.child});

  final Widget child;

  @override
  State<_SystemCameraHost> createState() => _SystemCameraHostState();
}

final class _SystemCameraHostState extends State<_SystemCameraHost>
    with WidgetsBindingObserver {
  @override
  void initState() {
    super.initState();
    _mountedHosts++;
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void dispose() {
    _mountedHosts--;
    WidgetsBinding.instance.removeObserver(this);
    _pending.value?.finish((ok: false, value: _cancelled));
    super.dispose();
  }

  /// The system back gesture dismisses an open scanner.
  @override
  Future<bool> didPopRoute() async {
    final request = _pending.value;
    if (request == null) {
      return false;
    }
    request.finish((ok: false, value: _cancelled));
    return true;
  }

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder<_ScanRequest?>(
      valueListenable: _pending,
      builder: (context, request, child) => Stack(
        fit: StackFit.expand,
        children: <Widget>[
          child!,
          if (request != null)
            _ScannerScreen(key: ObjectKey(request), request: request),
        ],
      ),
      child: widget.child,
    );
  }
}

/// The full-screen one-shot scanner: the first QR code, Cancel, or an error.
final class _ScannerScreen extends StatefulWidget {
  const _ScannerScreen({required this.request, super.key});

  final _ScanRequest request;

  @override
  State<_ScannerScreen> createState() => _ScannerScreenState();
}

final class _ScannerScreenState extends State<_ScannerScreen> {
  late final ms.MobileScannerController _controller =
      ms.MobileScannerController(
        facing: widget.request.front
            ? ms.CameraFacing.front
            : ms.CameraFacing.back,
        formats: const <ms.BarcodeFormat>[ms.BarcodeFormat.qrCode],
        detectionSpeed: ms.DetectionSpeed.noDuplicates,
      );

  @override
  void dispose() {
    unawaited(_controller.dispose());
    super.dispose();
  }

  void _onDetect(ms.BarcodeCapture capture) {
    for (final barcode in capture.barcodes) {
      final payload = barcode.rawValue;
      if (payload != null && payload.isNotEmpty) {
        widget.request.finish((ok: true, value: payload));
        return;
      }
    }
  }

  Widget _onError(BuildContext context, ms.MobileScannerException error) {
    final denied =
        error.errorCode == ms.MobileScannerErrorCode.permissionDenied;
    // Settle after this frame: the builder must not change the tree it builds.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      widget.request.finish((
        ok: false,
        value: denied ? _permissionDenied : _unavailable,
      ));
    });
    return const ColoredBox(color: Color(0xFF000000));
  }

  @override
  Widget build(BuildContext context) {
    final inset = MediaQuery.maybeOf(context)?.padding.top ?? 0;
    return ColoredBox(
      color: const Color(0xFF000000),
      child: Stack(
        fit: StackFit.expand,
        children: <Widget>[
          ms.MobileScanner(
            controller: _controller,
            onDetect: _onDetect,
            errorBuilder: _onError,
          ),
          Positioned(
            top: inset + 12,
            left: 12,
            child: Semantics(
              button: true,
              label: 'Cancel',
              child: GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: () =>
                    widget.request.finish((ok: false, value: _cancelled)),
                child: const SizedBox(
                  width: 48,
                  height: 48,
                  child: Center(
                    child: Text(
                      '\u2715',
                      style: TextStyle(color: Color(0xFFFFFFFF), fontSize: 24),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

Widget _viewfinder(
  BuildContext context, {
  required CameraFacing facing,
  required String semanticLabel,
  required List<Widget> overlayChildren,
  void Function(String data, String type)? onBarcodeScanned,
}) {
  return _Viewfinder(
    front: facing == CameraFacing.front,
    semanticLabel: semanticLabel,
    overlayChildren: overlayChildren,
    onBarcodeScanned: onBarcodeScanned,
  );
}

/// A live `CAMERA_VIEW` preview; reports each code, the same data again only
/// after [_repeatInterval].
final class _Viewfinder extends StatefulWidget {
  const _Viewfinder({
    required this.front,
    required this.semanticLabel,
    required this.overlayChildren,
    required this.onBarcodeScanned,
  });

  final bool front;
  final String semanticLabel;
  final List<Widget> overlayChildren;
  final void Function(String data, String type)? onBarcodeScanned;

  @override
  State<_Viewfinder> createState() => _ViewfinderState();
}

const _repeatInterval = Duration(milliseconds: 1500);

final class _ViewfinderState extends State<_Viewfinder> {
  late ms.MobileScannerController _controller = _create();
  String? _lastData;
  DateTime _lastAt = DateTime.fromMillisecondsSinceEpoch(0);

  ms.MobileScannerController _create() => ms.MobileScannerController(
    facing: widget.front ? ms.CameraFacing.front : ms.CameraFacing.back,
  );

  @override
  void didUpdateWidget(_Viewfinder old) {
    super.didUpdateWidget(old);
    if (old.front != widget.front) {
      unawaited(_controller.dispose());
      _controller = _create();
    }
  }

  @override
  void dispose() {
    unawaited(_controller.dispose());
    super.dispose();
  }

  void _onDetect(ms.BarcodeCapture capture) {
    final report = widget.onBarcodeScanned;
    if (report == null) {
      return;
    }
    for (final barcode in capture.barcodes) {
      final data = barcode.rawValue;
      if (data == null || data.isEmpty) {
        continue;
      }
      final now = DateTime.now();
      if (data == _lastData && now.difference(_lastAt) < _repeatInterval) {
        return;
      }
      _lastData = data;
      _lastAt = now;
      report(data, barcodeTypeName(barcode.format));
      return;
    }
  }

  @override
  Widget build(BuildContext context) {
    return Stack(
      fit: StackFit.expand,
      children: <Widget>[
        Semantics(
          label: widget.semanticLabel,
          container: true,
          child: ms.MobileScanner(
            controller: _controller,
            onDetect: _onDetect,
            errorBuilder: (context, error) =>
                const ColoredBox(color: Color(0xFF000000)),
          ),
        ),
        ...widget.overlayChildren,
      ],
    );
  }
}

/// The web runtime's (`BarcodeDetector`) name for a barcode format.
String barcodeTypeName(ms.BarcodeFormat format) => switch (format) {
  ms.BarcodeFormat.qrCode => 'qr_code',
  ms.BarcodeFormat.ean13 => 'ean_13',
  ms.BarcodeFormat.ean8 => 'ean_8',
  ms.BarcodeFormat.code128 => 'code_128',
  ms.BarcodeFormat.code39 => 'code_39',
  ms.BarcodeFormat.upcE => 'upc_e',
  ms.BarcodeFormat.upcA => 'upc_a',
  ms.BarcodeFormat.pdf417 => 'pdf417',
  ms.BarcodeFormat.aztec => 'aztec',
  ms.BarcodeFormat.dataMatrix => 'data_matrix',
  _ => 'unknown',
};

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

/// Signature-accurate subset of `package:mobile_scanner/mobile_scanner.dart`.
///
/// `dartc` lowers `MobileScanner` to the Aether native camera view; overlays go in
/// a surrounding `Stack`.
library mobile_scanner;

import 'widgets.dart';

enum CameraFacing { front, back }

enum DetectionSpeed { noDuplicates, normal, unrestricted }

enum BarcodeFormat {
  unknown,
  all,
  code128,
  code39,
  code93,
  codabar,
  dataMatrix,
  ean13,
  ean8,
  itf,
  qrCode,
  upcA,
  upcE,
  pdf417,
  aztec,
}

class Barcode {
  final String? rawValue;
  final String? displayValue;
  final BarcodeFormat format;
  const Barcode({
    this.rawValue,
    this.displayValue,
    this.format = BarcodeFormat.unknown,
  });
}

class BarcodeCapture {
  final List<Barcode> barcodes;
  const BarcodeCapture({this.barcodes = const <Barcode>[]});
}

enum MobileScannerErrorCode {
  controllerAlreadyInitialized,
  controllerDisposed,
  controllerInitializing,
  controllerNotAttached,
  controllerUninitialized,
  genericError,
  permissionDenied,
  unsupported,
}

class MobileScannerErrorDetails {
  final String? code;
  final String? message;
  const MobileScannerErrorDetails({this.code, this.message});
}

class MobileScannerException implements Exception {
  final MobileScannerErrorCode errorCode;
  final MobileScannerErrorDetails? errorDetails;
  const MobileScannerException({required this.errorCode, this.errorDetails});
}

class MobileScannerController {
  final bool autoStart;
  final CameraFacing facing;
  final bool torchEnabled;
  final DetectionSpeed detectionSpeed;
  final int detectionTimeoutMs;
  final List<BarcodeFormat> formats;
  final bool returnImage;
  final bool autoZoom;

  MobileScannerController({
    this.autoStart = true,
    this.facing = CameraFacing.back,
    this.torchEnabled = false,
    this.detectionSpeed = DetectionSpeed.normal,
    this.detectionTimeoutMs = 250,
    this.formats = const <BarcodeFormat>[],
    this.returnImage = false,
    this.autoZoom = false,
  });

  Future<void> start() async {}
  Future<void> stop() async {}
  Future<void> switchCamera() async {}
  Future<void> toggleTorch() async {}
  void dispose() {}
}

class MobileScanner extends Widget {
  final MobileScannerController? controller;
  final void Function(BarcodeCapture capture)? onDetect;
  final void Function(Object error, StackTrace stackTrace)? onDetectError;
  final BoxFit fit;
  final Widget Function(BuildContext context, MobileScannerException error)?
  errorBuilder;
  final Widget Function(BuildContext context)? placeholderBuilder;

  const MobileScanner({
    super.key,
    this.controller,
    this.onDetect,
    this.onDetectError,
    this.fit = BoxFit.cover,
    this.errorBuilder,
    this.placeholderBuilder,
  });
}

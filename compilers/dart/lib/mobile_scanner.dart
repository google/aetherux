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

class Barcode {
  final String? rawValue;
  final String? displayValue;
  const Barcode({this.rawValue, this.displayValue});
}

class BarcodeCapture {
  final List<Barcode> barcodes;
  const BarcodeCapture({this.barcodes = const <Barcode>[]});
}

class MobileScannerController {
  final CameraFacing facing;
  final bool torchEnabled;
  final DetectionSpeed detectionSpeed;

  MobileScannerController({
    this.facing = CameraFacing.back,
    this.torchEnabled = false,
    this.detectionSpeed = DetectionSpeed.normal,
  });

  Future<void> switchCamera() async {}
  Future<void> toggleTorch() async {}
  void dispose() {}
}

class MobileScanner extends Widget {
  final MobileScannerController? controller;
  final void Function(BarcodeCapture capture)? onDetect;
  final BoxFit fit;

  const MobileScanner({
    super.key,
    this.controller,
    this.onDetect,
    this.fit = BoxFit.cover,
  });
}

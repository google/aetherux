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

/// Dart/Flutter Native Assets build hook for running the Flutter tests outside
/// Bazel (`flutter test` in `client/flutter/sdk`).
///
/// Bundles the fixture builder's shared library from a prebuilt path
/// (`AETHER_FLUTTER_DEVTOOLS_LIB`) or from `bazel-bin` after
/// `bazel build //client/flutter/devtools:aether_flutter_devtools_shared`.
library;

import 'dart:io';

import 'package:code_assets/code_assets.dart';
import 'package:hooks/hooks.dart';

const String _assetName = 'aether_flutter_devtools';
const String _target =
    '//client/flutter/devtools:aether_flutter_devtools_shared';

String _dylibFileName(OS targetOs) {
  if (targetOs == OS.macOS || targetOs == OS.iOS) {
    return 'libaether_flutter_devtools_shared.dylib';
  }
  if (targetOs == OS.windows) {
    return 'aether_flutter_devtools_shared.dll';
  }
  return 'libaether_flutter_devtools_shared.so';
}

Future<void> main(List<String> args) async {
  await build(args, (input, output) async {
    if (!input.config.buildCodeAssets) {
      return;
    }
    final codeConfig = input.config.code;
    final targetOs = codeConfig.targetOS;

    final prebuiltPath = Platform.environment['AETHER_FLUTTER_DEVTOOLS_LIB'];
    final File libFile;
    if (prebuiltPath != null && prebuiltPath.isNotEmpty) {
      libFile = File(prebuiltPath);
    } else {
      final repoRoot = Directory.fromUri(
        input.packageRoot.resolve('../../../'),
      );
      libFile = File.fromUri(
        repoRoot.uri.resolve(
          'bazel-bin/client/flutter/devtools/${_dylibFileName(targetOs)}',
        ),
      );
    }
    if (!libFile.existsSync()) {
      throw StateError(
        'Missing ${libFile.path}: run `bazel build $_target` first, or set '
        'AETHER_FLUTTER_DEVTOOLS_LIB to the built library.',
      );
    }
    output.assets.code.add(
      CodeAsset(
        package: input.packageName,
        name: _assetName,
        linkMode: DynamicLoadingBundled(),
        file: libFile.absolute.uri,
      ),
    );
  });
}

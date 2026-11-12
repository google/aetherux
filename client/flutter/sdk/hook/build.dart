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

/// Dart/Flutter Native Assets build hook for standalone OSS builds (`flutter
/// run`, `flutter test`, `flutter build`).
///
/// Resolves `package:aether_flutter/aether_client_core_flutter` from either a
/// prebuilt library path (`AETHER_FLUTTER_CORE_LIB`) or Cargo (`cargo build
/// --release`) in `../../core/flutter`.
library;

import 'dart:io';

import 'package:native_assets_cli/code_assets.dart';
import 'package:native_assets_cli/native_assets_cli.dart';

const String _assetName = 'aether_client_core_flutter';

String _dylibFileName(OS targetOs) {
  if (targetOs == OS.macOS || targetOs == OS.iOS) {
    return 'libaether_client_core_flutter.dylib';
  }
  if (targetOs == OS.windows) {
    return 'aether_client_core_flutter.dll';
  }
  return 'libaether_client_core_flutter.so';
}

String? _rustTargetTriple(OS os, Architecture arch) {
  if (os == OS.android) {
    return switch (arch) {
      Architecture.arm64 => 'aarch64-linux-android',
      Architecture.arm => 'armv7-linux-androideabi',
      Architecture.x64 => 'x86_64-linux-android',
      _ => null,
    };
  }
  if (os == OS.iOS) {
    return switch (arch) {
      Architecture.arm64 => 'aarch64-apple-ios',
      Architecture.x64 => 'x86_64-apple-ios',
      _ => null,
    };
  }
  if (os == OS.macOS) {
    return switch (arch) {
      Architecture.arm64 => 'aarch64-apple-darwin',
      Architecture.x64 => 'x86_64-apple-darwin',
      _ => null,
    };
  }
  if (os == OS.linux) {
    return switch (arch) {
      Architecture.x64 => 'x86_64-unknown-linux-gnu',
      Architecture.arm64 => 'aarch64-unknown-linux-gnu',
      _ => null,
    };
  }
  if (os == OS.windows && arch == Architecture.x64) {
    return 'x86_64-pc-windows-msvc';
  }
  return null;
}

Future<void> main(List<String> args) async {
  await build(args, (input, output) async {
    if (!input.config.buildCodeAssets) {
      return;
    }
    final codeConfig = input.config.code;
    final targetOs = codeConfig.targetOS;
    final targetArch = codeConfig.targetArchitecture;

    final prebuiltPath = Platform.environment['AETHER_FLUTTER_CORE_LIB'];
    if (prebuiltPath != null && prebuiltPath.isNotEmpty) {
      final prebuiltFile = File(prebuiltPath);
      if (!prebuiltFile.existsSync()) {
        throw StateError(
          'AETHER_FLUTTER_CORE_LIB points to missing file: $prebuiltPath',
        );
      }
      output.assets.code.add(
        CodeAsset(
          package: input.packageName,
          name: _assetName,
          linkMode: DynamicLoadingBundled(),
          os: targetOs,
          architecture: targetArch,
          file: prebuiltFile.absolute.uri,
        ),
      );
      return;
    }

    final repoRoot = Directory.fromUri(input.packageRoot.resolve('../../../'));
    final bazelOutFile = File.fromUri(
      repoRoot.uri.resolve(
        'bazel-bin/client/core/flutter/${_dylibFileName(targetOs)}',
      ),
    );
    if (bazelOutFile.existsSync()) {
      output.assets.code.add(
        CodeAsset(
          package: input.packageName,
          name: _assetName,
          linkMode: DynamicLoadingBundled(),
          os: targetOs,
          architecture: targetArch,
          file: bazelOutFile.absolute.uri,
        ),
      );
      return;
    }

    final crateDir = Directory.fromUri(
      input.packageRoot.resolve('../../core/flutter/'),
    );
    final cargoToml = File.fromUri(crateDir.uri.resolve('Cargo.toml'));
    File libFile;
    if (cargoToml.existsSync()) {
      final triple = _rustTargetTriple(targetOs, targetArch);
      final cargoArgs = <String>[
        'build',
        '--release',
        if (triple != null) ...<String>['--target', triple],
      ];
      final result = await Process.run(
        'cargo',
        cargoArgs,
        workingDirectory: crateDir.path,
      );
      if (result.exitCode != 0) {
        throw StateError(
          'cargo build failed (${result.exitCode}):\n${result.stderr}',
        );
      }
      libFile = File.fromUri(
        crateDir.uri.resolve(
          triple != null
              ? 'target/$triple/release/${_dylibFileName(targetOs)}'
              : 'target/release/${_dylibFileName(targetOs)}',
        ),
      );
    } else {
      final bazelResult = await Process.run('bazel', const <String>[
        'build',
        '-c',
        'opt',
        '//client/core/flutter:aether_client_core_flutter',
      ], workingDirectory: repoRoot.path);
      if (bazelResult.exitCode != 0) {
        throw StateError(
          'bazel build //client/core/flutter:aether_client_core_flutter '
          'failed (${bazelResult.exitCode}):\n${bazelResult.stderr}',
        );
      }
      libFile = bazelOutFile;
    }
    output.assets.code.add(
      CodeAsset(
        package: input.packageName,
        name: _assetName,
        linkMode: DynamicLoadingBundled(),
        os: targetOs,
        architecture: targetArch,
        file: libFile.absolute.uri,
      ),
    );
  });
}

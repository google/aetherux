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

import 'package:flutter/widgets.dart';

import 'aether_bundle.dart';

/// Entrypoint for running the staged `<app>/flutter/` package directly via
/// `flutter run`.
void main() {
  WidgetsFlutterBinding.ensureInitialized();
  runApp(const StandaloneApp());
}

/// Minimal standalone shell mounting [AppScreen] without requiring
/// `package:flutter/material.dart`.
final class StandaloneApp extends StatelessWidget {
  /// Creates a standalone Aether host shell.
  const StandaloneApp({this.initialRoute, super.key});

  /// Optional route override (defaults to `aether_network_config.json`).
  final String? initialRoute;

  @override
  Widget build(BuildContext context) {
    return Directionality(
      textDirection: TextDirection.ltr,
      child: ColoredBox(
        color: const Color(0xFFFFFFFF),
        child: AppScreen(route: initialRoute),
      ),
    );
  }
}

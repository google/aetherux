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

import 'dart:convert';

import 'package:aether_flutter_devtools/aether_flutter_devtools.dart';
import 'package:aether_app_bundle/aether_bundle.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

final class _FakeAssetBundle extends CachingAssetBundle {
  _FakeAssetBundle({required this.strings, required this.bytes});

  final Map<String, String> strings;
  final Map<String, Uint8List> bytes;

  @override
  Future<String> loadString(String key, {bool cache = true}) async {
    final found = strings[key];
    if (found != null) {
      return found;
    }
    throw FlutterError('Asset not found: $key');
  }

  @override
  Future<ByteData> load(String key) async {
    final found = bytes[key];
    if (found != null) {
      return ByteData.sublistView(found);
    }
    final str = strings[key];
    if (str != null) {
      final encoded = Uint8List.fromList(utf8.encode(str));
      return ByteData.sublistView(encoded);
    }
    throw FlutterError('Asset not found: $key');
  }
}

void main() {
  testWidgets(
    'AppBundle loads staged package-prefixed routes and renders AppScreen',
    (tester) async {
      final homeLayout = FlutterDevtools.buildLayoutResponse(<String, Object?>{
        'title': 'Staged Home',
        'root': <String, Object?>{
          'id': 'root_box',
          'type': 'STACK',
          'style': <String, Object?>{
            'display': 'flex',
            'flexDirection': 'column',
            'padding': '16px',
          },
          'children': <Object?>[
            <String, Object?>{
              'id': 'headline',
              'type': 'TEXT',
              'text_value': 'Hello from staged Flutter bundle!',
            },
          ],
        },
      });
      final styleTable = FlutterDevtools.styleTableBytes();

      const prefix = 'packages/aether_app_bundle/';
      final fakeBundle = _FakeAssetBundle(
        strings: <String, String>{
          '${prefix}assets/aether_network_config.json': jsonEncode(
            <String, Object?>{
              'host': '127.0.0.1',
              'port': 8123,
              'default_route': '/home',
              'client_version': 'v7',
              'mode': 'production',
            },
          ),
          '${prefix}assets/aether_native_views.json': jsonEncode(
            <String, Object?>{
              'client_version': 'v7',
              'contract': 2,
              'packages': <String, String>{'@aether/custom-card': '1.0.0'},
              'untrusted_blocked': <String>['CustomCard'],
            },
          ),
          '${prefix}assets/routes_manifest.json': jsonEncode(<String, Object?>{
            'routes': <String, String>{'/home': 'assets/routes/home.pb'},
          }),
        },
        bytes: <String, Uint8List>{
          '${prefix}assets/_aether/styles/styles.latest.pb': styleTable,
          '${prefix}assets/routes/home.pb': homeLayout,
        },
      );

      final netCfg = await AppBundle.loadNetworkConfig(assetBundle: fakeBundle);
      expect(netCfg.port, 8123);
      expect(netCfg.defaultRoute, '/home');
      expect(netCfg.clientVersion, 'v7');

      final stamp = await AppBundle.loadNativeViewsStamp(
        assetBundle: fakeBundle,
      );
      expect(stamp.clientVersion, 'v7');
      expect(stamp.packages, <String, String>{'@aether/custom-card': '1.0.0'});
      expect(stamp.untrustedBlocked, <String>['CustomCard']);

      await tester.pumpWidget(
        WidgetsApp(
          color: const Color(0xFFFFFFFF),
          pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
            settings: settings,
            pageBuilder: (context, _, _) => builder(context),
          ),
          home: Center(
            child: SizedBox(
              width: 390,
              height: 844,
              child: AppScreen(assetBundle: fakeBundle),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(find.textContaining('Failed to load'), findsNothing);
      expect(
        find.text('Hello from staged Flutter bundle!', findRichText: true),
        findsOneWidget,
      );
    },
  );
}

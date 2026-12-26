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

/// Comprehensive unit and widget parity tests for `LAZY_VIEW`, `SUSPENSE`,
/// `ERROR_BOUNDARY`, and `FALLBACK` in the Flutter client runtime, mirroring
/// Android (`ComponentRegistryActionAndLazyViewTest.kt`) and iOS
/// (`LazyViewTest.swift`).
library;

import 'dart:async';
import 'dart:typed_data';

import 'package:aether_flutter_devtools/aether_flutter_devtools.dart';
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Widget _wrapViewport(Widget child, {Size size = const Size(360, 640)}) =>
    MediaQuery(
      data: MediaQueryData(size: size),
      child: WidgetsApp(
        color: const Color(0xFFFFFFFF),
        pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
          settings: settings,
          pageBuilder: (context, _, _) => builder(context),
        ),
        home: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(width: size.width, height: size.height, child: child),
        ),
      ),
    );

Uint8List _buildLayout(Map<String, Object?> spec) {
  final bytes = FlutterDevtools.buildLayoutResponse(spec);
  return bytes;
}

void _loadSpec(
  RuntimeController controller,
  Map<String, Object?> spec, {
  String routePath = '/test',
}) {
  final bytes = _buildLayout(spec);
  controller
    ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
    ..loadLayoutBytes(bytes, routePath: routePath, isTrusted: true);
}

Uint8List _textScreenBytes(String id, String text) {
  final bytes = FlutterDevtools.buildLayoutResponse(<String, Object?>{
    'root': <String, Object?>{
      'id': id,
      'type': 'BOX',
      'children': <Object?>[
        <String, Object?>{'id': '${id}_text', 'type': 'TEXT', 'text': text},
      ],
    },
  });
  return bytes;
}

void main() {
  setUpAll(ensureDefaultAetherTokensLoaded);

  tearDown(() {
    LazyViewHttp.fetcher = null;
    LazyViewHttp.lfhCache.clear();
  });

  group('resolveAetherRelativeRouteUrl & ensureAetherPbSuffix', () {
    test('resolves relative, parent, root, and external URLs', () {
      expect(
        resolveAetherRelativeRouteUrl(
          'sub/panel',
          activeScreenPath: '/demo/tsx/07_forms',
        ),
        '/demo/tsx/sub/panel',
      );
      expect(
        resolveAetherRelativeRouteUrl(
          '../01_hello',
          activeScreenPath: '/demo/tsx/07_forms',
        ),
        '/demo/01_hello',
      );
      expect(
        resolveAetherRelativeRouteUrl(
          '/root/screen',
          activeScreenPath: '/demo/tsx/07_forms',
        ),
        '/root/screen',
      );
      expect(
        resolveAetherRelativeRouteUrl(
          'demo/tsx/02_state',
          activeScreenPath: '/demo/tsx/07_forms',
        ),
        '/demo/tsx/02_state',
      );
      expect(
        resolveAetherRelativeRouteUrl(
          'reference_app/home',
          activeScreenPath: '/demo/tsx/07_forms',
        ),
        '/reference_app/home',
      );
      expect(
        resolveAetherRelativeRouteUrl(
          'https://cdn.example.com/view.pb',
          activeScreenPath: '/demo/tsx/07_forms',
        ),
        'https://cdn.example.com/view.pb',
      );
      expect(
        resolveAetherRelativeRouteUrl('panel', activeScreenPath: null),
        '/demo/tsx/panel',
      );
    });

    test('ensureAetherPbSuffix appends .pb before query and fragment', () {
      expect(ensureAetherPbSuffix('/demo/tsx/panel'), '/demo/tsx/panel.pb');
      expect(ensureAetherPbSuffix('/demo/tsx/panel.pb'), '/demo/tsx/panel.pb');
      expect(
        ensureAetherPbSuffix('/demo/tsx/panel?tab=2'),
        '/demo/tsx/panel.pb?tab=2',
      );
    });
  });

  group('dropStaleLazyLayout', () {
    test('publishes matching URL and disposes superseded controller', () {
      final oldCtrl = RuntimeController();
      final newCtrl = RuntimeController();
      final current = LoadedLazyLayout(url: '/old', controller: oldCtrl);
      final fetched = LoadedLazyLayout(url: '/new', controller: newCtrl);

      final result = dropStaleLazyLayout(
        current: current,
        fetched: fetched,
        latestUrl: '/new',
      );
      expect(result, same(fetched));
      expect(oldCtrl.isDisposed, isTrue);
      expect(newCtrl.isDisposed, isFalse);
      newCtrl.dispose();
    });

    test('drops stale fetched layout and disposes its controller', () {
      final oldCtrl = RuntimeController();
      final staleCtrl = RuntimeController();
      final current = LoadedLazyLayout(url: '/current', controller: oldCtrl);
      final stale = LoadedLazyLayout(url: '/stale', controller: staleCtrl);

      final result = dropStaleLazyLayout(
        current: current,
        fetched: stale,
        latestUrl: '/newer',
      );
      expect(result, isNull);
      expect(staleCtrl.isDisposed, isTrue);
      expect(oldCtrl.isDisposed, isFalse);
      oldCtrl.dispose();
    });
  });

  group('LAZY_VIEW, SUSPENSE, ERROR_BOUNDARY, and FALLBACK widget parity', () {
    testWidgets(
      'LAZY_VIEW fetches relative .pb layout, sends native headers, replaces '
      'inline fallback children, and inherits parent typography',
      (tester) async {
        Uri? requestedUri;
        Map<String, String>? requestedHeaders;

        final subBytes = _textScreenBytes('sub', 'Loaded Sub-Layout Content');
        LazyViewHttp.fetcher = (uri, headers) async {
          requestedUri = uri;
          requestedHeaders = headers;
          return (
            statusCode: 200,
            body: subBytes,
            headers: const <String, String>{},
          );
        };

        final controller = RuntimeController();
        addTearDown(controller.dispose);
        controller.actionDispatcher.currentOrigin = 'http://127.0.0.1:9100';

        _loadSpec(controller, <String, Object?>{
          'root': <String, Object?>{
            'id': 'host_root',
            'type': 'BOX',
            'children': <Object?>[
              <String, Object?>{
                'id': 'lazy_1',
                'type': 'LAZY_VIEW',
                'url': 'panels/detail',
                'style': <String, Object?>{'font_size': '22px'},
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'inline_ph',
                    'type': 'TEXT',
                    'text': 'Inline Placeholder',
                  },
                ],
              },
            ],
          },
        }, routePath: '/demo/tsx/07_forms');
        controller.stateStore.setString(
          'sys.active_route',
          '/demo/tsx/07_forms',
        );

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pumpAndSettle();

        expect(
          requestedUri?.toString(),
          'http://127.0.0.1:9100/demo/tsx/panels/detail.pb',
        );
        expect(requestedHeaders?['X-Aether-Client'], 'native');
        // A streamed layout preferred (STATE_SEMANTICS.md §27 rule 6).
        expect(requestedHeaders?['Accept'], LayoutStream.accept);
        expect(
          find.text('Loaded Sub-Layout Content', findRichText: true),
          findsOneWidget,
        );
        expect(
          find.text('Inline Placeholder', findRichText: true),
          findsNothing,
        );
      },
    );

    testWidgets(
      'LAZY_VIEW prefers parent controller currentPath over stale sys.active_route',
      (tester) async {
        Uri? requestedUri;
        final subBytes = _textScreenBytes('feed', 'Feed Item Content');
        LazyViewHttp.fetcher = (uri, headers) async {
          requestedUri = uri;
          return (
            statusCode: 200,
            body: subBytes,
            headers: const <String, String>{},
          );
        };

        final controller = RuntimeController();
        addTearDown(controller.dispose);
        controller.actionDispatcher.currentOrigin = 'http://127.0.0.1:9100';
        // Simulate Lesson 04's in-page <Router> leaving sys.active_route = "/home"
        // before navigating to Lesson 05 (/jsx/05_scroll_repeating_feeds).
        controller.stateStore.setString('sys.active_route', '/home');

        _loadSpec(controller, <String, Object?>{
          'root': <String, Object?>{
            'id': 'lesson_05_root',
            'type': 'BOX',
            'children': <Object?>[
              <String, Object?>{
                'id': 'lazy_feed',
                'type': 'LAZY_VIEW',
                'url': 'lazy_feed_item',
              },
            ],
          },
        }, routePath: '/jsx/05_scroll_repeating_feeds');

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pumpAndSettle();

        expect(
          requestedUri?.toString(),
          'http://127.0.0.1:9100/jsx/lazy_feed_item.pb',
        );
        expect(
          find.text('Feed Item Content', findRichText: true),
          findsOneWidget,
        );
      },
    );

    testWidgets(
      'LAZY_VIEW first load suspends nearest SUSPENSE showing FALLBACK and '
      'reveals content once settled',
      (tester) async {
        final completer = Completer<LazyViewFetchResult>();
        final settledBytes = _textScreenBytes(
          'settled',
          'Settled Lazy Content',
        );
        LazyViewHttp.fetcher = (uri, headers) => completer.future;

        final controller = RuntimeController();
        addTearDown(controller.dispose);

        _loadSpec(controller, <String, Object?>{
          'root': <String, Object?>{
            'id': 'suspense_root',
            'type': 'BOX',
            'children': <Object?>[
              <String, Object?>{
                'id': 'susp_1',
                'type': 'SUSPENSE',
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'susp_fb',
                    'type': 'FALLBACK',
                    'children': <Object?>[
                      <String, Object?>{
                        'id': 'susp_fb_txt',
                        'type': 'TEXT',
                        'text': 'Loading Suspense Fallback...',
                      },
                    ],
                  },
                  <String, Object?>{
                    'id': 'lazy_in_suspense',
                    'type': 'LAZY_VIEW',
                    'url': '/lazy/panel',
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        // While the LAZY_VIEW fetch is in flight, SUSPENSE is pending and shows
        // its FALLBACK.
        expect(controller.isPendingSuspense('susp_1'), isTrue);
        expect(
          controller.stateStore.getString(RuntimeController.suspensePendingKey),
          'susp_1',
        );
        expect(
          find.text('Loading Suspense Fallback...', findRichText: true),
          findsOneWidget,
        );

        // Complete the fetch and verify SUSPENSE settles and reveals the loaded
        // sub-layout.
        completer.complete((
          statusCode: 200,
          body: settledBytes,
          headers: const <String, String>{},
        ));
        await tester.pumpAndSettle();

        expect(controller.isPendingSuspense('susp_1'), isFalse);
        expect(
          controller.stateStore.getString(RuntimeController.suspensePendingKey),
          isEmpty,
        );
        expect(
          find.text('Settled Lazy Content', findRichText: true),
          findsOneWidget,
        );
        expect(
          find.text('Loading Suspense Fallback...', findRichText: true),
          findsNothing,
        );
      },
    );

    testWidgets(
      'LAZY_VIEW failure marks nearest ERROR_BOUNDARY to render FALLBACK and '
      'recovery clears it while preserving other boundaries',
      (tester) async {
        var shouldFail = true;
        final recoveredBytes = _textScreenBytes('ok', 'Recovered Lazy View');
        LazyViewHttp.fetcher = (uri, headers) async {
          if (shouldFail) {
            return (
              statusCode: 500,
              body: Uint8List(0),
              headers: const <String, String>{},
            );
          }
          return (
            statusCode: 200,
            body: recoveredBytes,
            headers: const <String, String>{},
          );
        };

        final controller = RuntimeController();
        addTearDown(controller.dispose);
        controller.stateStore.setString('lazy.url', '/lazy/fail_first');
        controller.markErrorBoundary('other_eb', errored: true);

        _loadSpec(controller, <String, Object?>{
          'root': <String, Object?>{
            'id': 'eb_root',
            'type': 'BOX',
            'children': <Object?>[
              <String, Object?>{
                'id': 'eb_lazy',
                'type': 'ERROR_BOUNDARY',
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'eb_fb',
                    'type': 'FALLBACK',
                    'children': <Object?>[
                      <String, Object?>{
                        'id': 'eb_fb_txt',
                        'type': 'TEXT',
                        'text': 'Error Boundary Fallback!',
                      },
                    ],
                  },
                  <String, Object?>{
                    'id': 'lazy_eb_child',
                    'type': 'LAZY_VIEW',
                    'url': '/lazy/fail_first',
                    'bindings': <Object?>[
                      <String, Object?>{
                        'field': 'URL',
                        'key': 'lazy.url',
                        'ast': <String, Object?>{'ident': 'lazy.url'},
                      },
                    ],
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pumpAndSettle();

        expect(controller.isErroredBoundary('eb_lazy'), isTrue);
        expect(controller.isErroredBoundary('other_eb'), isTrue);
        expect(
          find.text('Error Boundary Fallback!', findRichText: true),
          findsOneWidget,
        );

        // Now recover by updating the bound URL to a working endpoint and
        // clearing eb_lazy so the LAZY_VIEW mounts and succeeds.
        shouldFail = false;
        controller.markErrorBoundary('eb_lazy', errored: false);
        controller.stateStore.setString('lazy.url', '/lazy/succeed_second');
        await tester.pumpAndSettle();

        expect(controller.isErroredBoundary('eb_lazy'), isFalse);
        expect(controller.isErroredBoundary('other_eb'), isTrue);
        expect(
          find.text('Recovered Lazy View', findRichText: true),
          findsOneWidget,
        );
      },
    );

    testWidgets(
      'Unloaded LAZY_VIEW reserves 140dp default placeholder minHeight',
      (tester) async {
        final completer = Completer<LazyViewFetchResult>();
        LazyViewHttp.fetcher = (uri, headers) => completer.future;

        final controller = RuntimeController();
        addTearDown(controller.dispose);

        _loadSpec(controller, <String, Object?>{
          'root': <String, Object?>{
            'id': 'placeholder_root',
            'type': 'BOX',
            'children': <Object?>[
              <String, Object?>{
                'id': 'lazy_placeholder',
                'type': 'LAZY_VIEW',
                'url': '/lazy/slow',
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'loading_txt',
                    'type': 'TEXT',
                    'text': 'Loading...',
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        final box = tester.getSize(find.byType(LazyViewWidget));
        expect(
          box.height,
          greaterThanOrEqualTo(LazyViewWidget.placeholderMinHeight),
        );
      },
    );

    testWidgets('Bound url reload keeps previous layout visible until new fetch finishes '
        'and unloads when url is cleared to empty', (tester) async {
      final firstBytes = _textScreenBytes('first', 'First Panel');
      final secondBytes = _textScreenBytes('second', 'Second Panel');
      final secondFetch = Completer<LazyViewFetchResult>();
      LazyViewHttp.fetcher = (uri, headers) async {
        if (uri.path.endsWith('/first.pb')) {
          return (
            statusCode: 200,
            body: firstBytes,
            headers: const <String, String>{},
          );
        }
        return secondFetch.future;
      };

      final controller = RuntimeController();
      addTearDown(controller.dispose);
      controller.stateStore.setString('panel.url', '/first');

      _loadSpec(controller, <String, Object?>{
        'root': <String, Object?>{
          'id': 'bound_url_root',
          'type': 'BOX',
          'children': <Object?>[
            <String, Object?>{
              'id': 'lazy_bound',
              'type': 'LAZY_VIEW',
              'url': '/first',
              'bindings': <Object?>[
                <String, Object?>{
                  'field': 'URL',
                  'key': 'panel.url',
                  'ast': <String, Object?>{'ident': 'panel.url'},
                },
              ],
              'children': <Object?>[
                <String, Object?>{
                  'id': 'unloaded_fb',
                  'type': 'TEXT',
                  'text': 'Unloaded Fallback',
                },
              ],
            },
          ],
        },
      });

      await tester.pumpWidget(
        _wrapViewport(AetherHost(controller: controller)),
      );
      await tester.pumpAndSettle();
      expect(find.text('First Panel', findRichText: true), findsOneWidget);

      // Switch bound url to `/second` while `secondFetch` is still pending:
      // `First Panel` stays visible on screen (no flash to Unloaded Fallback).
      controller.stateStore.setString('panel.url', '/second');
      await tester.pump();
      expect(find.text('First Panel', findRichText: true), findsOneWidget);
      expect(find.text('Unloaded Fallback', findRichText: true), findsNothing);

      // Complete `/second` fetch -> swaps to `Second Panel`.
      secondFetch.complete((
        statusCode: 200,
        body: secondBytes,
        headers: const <String, String>{},
      ));
      await tester.pumpAndSettle();
      expect(find.text('Second Panel', findRichText: true), findsOneWidget);
      expect(find.text('First Panel', findRichText: true), findsNothing);

      // Clear bound url to `""` -> unloads back to inline children.
      controller.stateStore.setString('panel.url', '');
      await tester.pumpAndSettle();
      expect(
        find.text('Unloaded Fallback', findRichText: true),
        findsOneWidget,
      );
      expect(find.text('Second Panel', findRichText: true), findsNothing);
    });

    testWidgets(
      'Unloaded LAZY_VIEW honors explicit min_height and SUSPENSE without '
      'FALLBACK is not suspended',
      (tester) async {
        final completer = Completer<LazyViewFetchResult>();
        LazyViewHttp.fetcher = (uri, headers) => completer.future;

        final controller = RuntimeController();
        addTearDown(controller.dispose);

        _loadSpec(controller, <String, Object?>{
          'root': <String, Object?>{
            'id': 'explicit_min_root',
            'type': 'BOX',
            'children': <Object?>[
              <String, Object?>{
                'id': 'susp_no_fb',
                'type': 'SUSPENSE',
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'lazy_custom_min',
                    'type': 'LAZY_VIEW',
                    'url': '/lazy/custom',
                    'style': <String, Object?>{'min_height': '220px'},
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        expect(controller.isPendingSuspense('susp_no_fb'), isFalse);
        final box = tester.getSize(find.byType(LazyViewWidget));
        expect(box.height, closeTo(220.0, 0.5));
      },
    );

    testWidgets(
      'Unmounting LAZY_VIEW while fetch is in flight settles its SUSPENSE source',
      (tester) async {
        final completer = Completer<LazyViewFetchResult>();
        LazyViewHttp.fetcher = (uri, headers) => completer.future;

        final controller = RuntimeController();
        addTearDown(controller.dispose);

        _loadSpec(controller, <String, Object?>{
          'root': <String, Object?>{
            'id': 'unmount_suspense_root',
            'type': 'BOX',
            'children': <Object?>[
              <String, Object?>{
                'id': 'susp_unmount',
                'type': 'SUSPENSE',
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'susp_unmount_fb',
                    'type': 'FALLBACK',
                    'children': <Object?>[
                      <String, Object?>{
                        'id': 'susp_unmount_fb_txt',
                        'type': 'TEXT',
                        'text': 'Pending...',
                      },
                    ],
                  },
                  <String, Object?>{
                    'id': 'lazy_unmount',
                    'type': 'LAZY_VIEW',
                    'url': '/lazy/in_flight',
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();
        expect(controller.isPendingSuspense('susp_unmount'), isTrue);

        // Unmount the viewport while the fetch is still in flight.
        await tester.pumpWidget(const SizedBox.shrink());
        await tester.pump();

        expect(controller.isPendingSuspense('susp_unmount'), isFalse);
        expect(
          controller.stateStore.getString(RuntimeController.suspenseSourcesKey),
          isEmpty,
        );
      },
    );

    testWidgets('LAZY_VIEW integrates with AuthManager 401 refresh-and-retry, '
        'LFH 304 retry, and interactive actions in sub-viewport', (
      tester,
    ) async {
      final subBytes = FlutterDevtools.buildLayoutResponse(<String, Object?>{
        'root': <String, Object?>{
          'id': 'interactive_sub_root',
          'type': 'BOX',
          'children': <Object?>[
            <String, Object?>{
              'id': 'sub_btn',
              'type': 'BUTTON',
              'text': 'Tap Inside LazyView',
              'actions': <Object?>[
                <String, Object?>{
                  'trigger': 'onTap',
                  'commands': <Object?>[
                    <String, Object?>{
                      'kind': 'set_state',
                      'key': 'sub.tapped',
                      'value': 'yes',
                    },
                  ],
                },
              ],
            },
          ],
        },
      });

      var callCount = 0;
      final seenAuthHeaders = <String?>[];
      final seenLfhHeaders = <String?>[];

      LazyViewHttp.lfhCache.addLfh('lfh_cached_test');
      LazyViewHttp.fetcher = (uri, headers) async {
        callCount++;
        seenAuthHeaders.add(headers['Authorization']);
        seenLfhHeaders.add(headers['X-Aether-LFHs']);
        if (callCount == 1) {
          return (
            statusCode: 401,
            body: Uint8List(0),
            headers: const <String, String>{},
          );
        }
        if (callCount == 2 && headers.containsKey('X-Aether-LFHs')) {
          return (
            statusCode: 304,
            body: Uint8List(0),
            headers: const <String, String>{},
          );
        }
        return (
          statusCode: 200,
          body: subBytes,
          headers: const <String, String>{'x-aether-lfh': 'lfh_new_test'},
        );
      };

      final controller = RuntimeController();
      addTearDown(controller.dispose);
      controller.actionDispatcher.currentOrigin = 'https://app.example.com';

      final credProvider = _TestCredentialProvider();
      final authManager = AuthManager(
        stateStore: controller.stateStore,
        policy: const AuthPolicy(mode: AuthMode.bearer),
        credentialProvider: credProvider,
      );
      addTearDown(authManager.dispose);
      controller.authManager = authManager;

      _loadSpec(controller, <String, Object?>{
        'root': <String, Object?>{
          'id': 'auth_lazy_root',
          'type': 'BOX',
          'children': <Object?>[
            <String, Object?>{
              'id': 'lazy_auth',
              'type': 'LAZY_VIEW',
              'url': 'https://app.example.com/secure/panel',
            },
          ],
        },
      });

      await tester.pumpWidget(
        _wrapViewport(AetherHost(controller: controller)),
      );
      await tester.pumpAndSettle();

      expect(credProvider.refreshCalls, 1);
      expect(seenAuthHeaders.first, 'Bearer stale_tok');
      expect(seenAuthHeaders.last, 'Bearer fresh_tok');
      expect(seenLfhHeaders[1], 'lfh_cached_test');
      expect(seenLfhHeaders.last, isNull);
      expect(LazyViewHttp.lfhCache.recentLfhs, contains('lfh_new_test'));

      expect(
        find.text('Tap Inside LazyView', findRichText: true),
        findsOneWidget,
      );
      await tester.tap(find.text('Tap Inside LazyView', findRichText: true));
      await tester.pump();
      expect(controller.stateStore.getString('sub.tapped'), 'yes');
    });
  });

  group('No first-frame flash (STATE_SEMANTICS.md §27 rule 5)', () {
    Map<String, Object?> suspenseScreen(String prefix, Object? content) =>
        <String, Object?>{
          'root': <String, Object?>{
            'id': '${prefix}_root',
            'type': 'STACK',
            'style': <String, Object?>{'flexDirection': 'column'},
            'children': <Object?>[
              <String, Object?>{
                'id': '${prefix}_sus',
                'type': 'SUSPENSE',
                'children': <Object?>[
                  <String, Object?>{
                    'id': '${prefix}_fb',
                    'type': 'FALLBACK',
                    'children': <Object?>[
                      <String, Object?>{
                        'id': '${prefix}_fb_txt',
                        'type': 'TEXT',
                        'text': 'Waiting',
                      },
                    ],
                  },
                  content,
                ],
              },
            ],
          },
        };

    test('a real source replaces its suspense seed', () {
      // Whichever viewport seeded it; and a viewport drops only its own seeds.
      expect(
        RuntimeController.nextSuspenseSources(
          'a|seed:1 b|seed:1 a|seed:2',
          'a',
          'lv:1',
        ),
        <String>['b|seed:1', 'a|lv:1'],
      );
      expect(
        RuntimeController.unseededSuspenseSources(
          'b|seed:1 a|lv:1 c|seed:2 d|seed',
          '1',
        ),
        <String>['a|lv:1', 'c|seed:2'],
      );
    });

    testWidgets(
      'a SUSPENSE holding a lazy view is pending from the layout apply and its '
      'first frame shows the FALLBACK',
      (tester) async {
        final completer = Completer<LazyViewFetchResult>();
        LazyViewHttp.fetcher = (uri, headers) => completer.future;
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        _loadSpec(
          controller,
          suspenseScreen('sd', <String, Object?>{
            'id': 'sd_lv',
            'type': 'LAZY_VIEW',
            'url': '/sd_lv',
          }),
        );
        expect(controller.isPendingSuspense('sd_sus'), isTrue);

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        // The very first frame.
        expect(find.text('Waiting', findRichText: true), findsOneWidget);
        await tester.pump();
        await tester.pump();
        final sources =
            controller.stateStore.getString(
              RuntimeController.suspenseSourcesKey,
            ) ??
            '';
        expect(sources, startsWith('sd_sus|'));
        expect(sources, isNot(contains('|seed')));
        completer.complete((
          statusCode: 404,
          body: Uint8List(0),
          headers: const <String, String>{},
        ));
        await tester.pumpAndSettle();
      },
    );

    testWidgets('a seed no source claims is dropped after the first frames', (
      tester,
    ) async {
      final controller = RuntimeController();
      addTearDown(controller.dispose);
      _loadSpec(
        controller,
        suspenseScreen('un', <String, Object?>{
          'id': 'un_box',
          'type': 'BOX',
          'hidden': true,
          'children': <Object?>[
            <String, Object?>{
              'id': 'un_lv',
              'type': 'LAZY_VIEW',
              'url': '/un_lv',
            },
          ],
        }),
      );
      expect(controller.isPendingSuspense('un_sus'), isTrue);
      await tester.pumpWidget(
        _wrapViewport(AetherHost(controller: controller)),
      );
      await tester.pumpAndSettle();
      expect(controller.isPendingSuspense('un_sus'), isFalse);
    });
  });

  group('When a LAZY_VIEW loads (STATE_SEMANTICS.md "Lazy view loading")', () {
    Map<String, Object?> farSpacer(String id) => <String, Object?>{
      'id': id,
      'type': 'BOX',
      'style': <String, Object?>{
        'width': '360px',
        'height': '20000px',
        'flexShrink': '0',
      },
    };

    test('near means within one viewport of the screen', () {
      const vp = Size(100, 200);
      expect(
        isAetherNearViewport(const Rect.fromLTWH(10, 10, 5, 5), vp),
        isTrue,
      );
      expect(
        isAetherNearViewport(const Rect.fromLTWH(0, 400, 5, 5), vp),
        isTrue,
      );
      expect(
        isAetherNearViewport(const Rect.fromLTWH(0, 401, 5, 5), vp),
        isFalse,
      );
      expect(
        isAetherNearViewport(const Rect.fromLTWH(201, 0, 5, 5), vp),
        isFalse,
      );
      expect(
        isAetherNearViewport(const Rect.fromLTWH(0, -205, 5, 5), vp),
        isTrue,
      );
      expect(
        isAetherNearViewport(const Rect.fromLTWH(0, -206, 5, 5), vp),
        isFalse,
      );
      expect(
        isAetherNearViewport(const Rect.fromLTWH(-105, 0, 5, 5), vp),
        isTrue,
      );
      expect(
        isAetherNearViewport(const Rect.fromLTWH(0, 400, 0, 0), vp),
        isTrue,
      );
    });

    test('the outermost pending SUSPENSE stands in for a hidden lazy view', () {
      const nearestFirst = <String>['inner', 'middle', 'outer'];
      bool pendingIn(String list, String id) => list.split(' ').contains(id);
      expect(
        aetherHidingSuspenseId(
          nearestFirst,
          (id) => pendingIn('inner middle', id),
        ),
        'middle',
      );
      expect(
        aetherHidingSuspenseId(
          nearestFirst,
          (id) => pendingIn('outer inner', id),
        ),
        'outer',
      );
      expect(aetherHidingSuspenseId(nearestFirst, (id) => false), isNull);
      expect(aetherLazyViewWaitsForViewport(0), isTrue);
      expect(aetherLazyViewWaitsForViewport(2), isTrue);
      expect(
        aetherLazyViewWaitsForViewport(aetherLoadingStrategyEager),
        isFalse,
      );
    });

    testWidgets(
      'an offscreen lazy view waits until scrolled near while an eager one '
      'loads at once',
      (tester) async {
        final requested = <String>[];
        LazyViewHttp.fetcher = (uri, headers) async {
          requested.add(uri.path);
          return (
            statusCode: 404,
            body: Uint8List(0),
            headers: const <String, String>{},
          );
        };
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        _loadSpec(controller, <String, Object?>{
          'root': <String, Object?>{
            'id': 'near_sv',
            'type': 'SCROLL_VIEW',
            'style': <String, Object?>{
              'width': '360px',
              'height': '640px',
              'flexDirection': 'column',
            },
            'children': <Object?>[
              farSpacer('near_spacer'),
              <String, Object?>{
                'id': 'near_eager',
                'type': 'LAZY_VIEW',
                'url': '/near_eager',
                'loading': 'eager',
              },
              <String, Object?>{
                'id': 'near_lazy',
                'type': 'LAZY_VIEW',
                'url': '/near_lazy',
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pumpAndSettle();
        expect(requested, contains('/near_eager.pb'));
        expect(requested, isNot(contains('/near_lazy.pb')));

        tester
            .state<ScrollableState>(find.byType(Scrollable).first)
            .position
            .jumpTo(20000);
        await tester.pumpAndSettle();
        expect(requested, contains('/near_lazy.pb'));
      },
    );

    testWidgets(
      'a lazy view under a far pending SUSPENSE waits for its FALLBACK and '
      'holds it pending',
      (tester) async {
        final requested = <String>[];
        LazyViewHttp.fetcher = (uri, headers) async {
          requested.add(uri.path);
          return (
            statusCode: 404,
            body: Uint8List(0),
            headers: const <String, String>{},
          );
        };
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        _loadSpec(controller, <String, Object?>{
          'root': <String, Object?>{
            'id': 'far_sv',
            'type': 'SCROLL_VIEW',
            'style': <String, Object?>{
              'width': '360px',
              'height': '640px',
              'flexDirection': 'column',
            },
            'children': <Object?>[
              farSpacer('far_spacer'),
              <String, Object?>{
                'id': 'far_sus',
                'type': 'SUSPENSE',
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'far_fb',
                    'type': 'FALLBACK',
                    'children': <Object?>[
                      <String, Object?>{
                        'id': 'far_fb_txt',
                        'type': 'TEXT',
                        'text': 'Later',
                      },
                    ],
                  },
                  <String, Object?>{
                    'id': 'far_lv',
                    'type': 'LAZY_VIEW',
                    'url': '/far_lv',
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pumpAndSettle();
        expect(controller.isPendingSuspense('far_sus'), isTrue);
        expect(requested, isEmpty);

        tester
            .state<ScrollableState>(find.byType(Scrollable).first)
            .position
            .jumpTo(20000);
        await tester.pumpAndSettle();
        expect(requested, contains('/far_lv.pb'));
      },
    );

    testWidgets('a viewport resize alone brings a waiting lazy view near', (
      tester,
    ) async {
      final requested = <String>[];
      LazyViewHttp.fetcher = (uri, headers) async {
        requested.add(uri.path);
        return (
          statusCode: 404,
          body: Uint8List(0),
          headers: const <String, String>{},
        );
      };
      final controller = RuntimeController();
      addTearDown(controller.dispose);
      _loadSpec(controller, <String, Object?>{
        'root': <String, Object?>{
          'id': 'rs_root',
          'type': 'STACK',
          'style': <String, Object?>{'flexDirection': 'column'},
          'children': <Object?>[
            <String, Object?>{
              'id': 'rs_spacer',
              'type': 'BOX',
              'style': <String, Object?>{
                'width': '100px',
                'height': '700px',
                'flexShrink': '0',
              },
            },
            <String, Object?>{
              'id': 'rs_lv',
              'type': 'LAZY_VIEW',
              'url': '/rs_lv',
            },
          ],
        },
      });

      // 700px down, below a 300px-tall viewport's 600px margin.
      await tester.pumpWidget(
        _wrapViewport(
          AetherHost(controller: controller),
          size: const Size(360, 300),
        ),
      );
      await tester.pumpAndSettle();
      expect(requested, isEmpty);

      // Taller, the same box is within a viewport: nothing moved but the size.
      await tester.pumpWidget(
        _wrapViewport(
          AetherHost(controller: controller),
          size: const Size(360, 400),
        ),
      );
      await tester.pumpAndSettle();
      expect(requested, contains('/rs_lv.pb'));
    });

    testWidgets(
      'queryAetherLayoutInsets and loaded LAZY_VIEW preserve asymmetric [L, T, R, B] insets',
      (tester) async {
        final subBytes = _textScreenBytes('sub_asym', 'Asymmetric Content');
        LazyViewHttp.fetcher = (uri, headers) async => (
          statusCode: 200,
          body: subBytes,
          headers: const <String, String>{},
        );

        final controller = RuntimeController();
        addTearDown(controller.dispose);
        controller.actionDispatcher.currentOrigin = 'http://127.0.0.1:9100';

        // CSS padding shorthand is top right bottom left: [6, 10, 14, 20], plus
        // uniform 2px border => physical [left=22, top=8, right=12, bottom=16].
        _loadSpec(controller, <String, Object?>{
          'root': <String, Object?>{
            'id': 'asym_root',
            'type': 'BOX',
            'children': <Object?>[
              <String, Object?>{
                'id': 'asym_lazy',
                'type': 'LAZY_VIEW',
                'url': '/asym_sub',
                'style': <String, Object?>{
                  'padding': '6px 10px 14px 20px',
                  'borderWidth': '2px',
                },
              },
            ],
          },
        });

        final lazyNode = controller.tree.findById('asym_lazy');
        expect(lazyNode.isValid, isTrue);
        expect(
          queryAetherLayoutInsets(controller.viewportPtr, lazyNode.handle),
          const EdgeInsets.fromLTRB(22.0, 8.0, 12.0, 16.0),
        );

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pumpAndSettle();

        final loadedRoot = find.byKey(
          const ValueKey<String>('aether_lazy_loaded_/asym_sub'),
        );
        expect(loadedRoot, findsOneWidget);
        final hostPadding = tester.widget<Padding>(
          find.descendant(of: loadedRoot, matching: find.byType(Padding)).first,
        );
        expect(
          hostPadding.padding,
          const EdgeInsets.fromLTRB(22.0, 8.0, 12.0, 16.0),
        );
      },
    );
  });
}

final class _TestCredentialProvider implements CredentialProvider {
  String _token = 'stale_tok';
  int refreshCalls = 0;
  final StreamController<AuthSnapshot> _ctrl =
      StreamController<AuthSnapshot>.broadcast();

  @override
  AuthSnapshot get currentSnapshot => const AuthSnapshot(status: 'signed_in');

  @override
  Stream<AuthSnapshot> get snapshots => _ctrl.stream;

  @override
  Future<Map<String, String>> authorizationHeaders(AuthMode mode) async =>
      <String, String>{'Authorization': 'Bearer $_token'};

  @override
  Future<String?> refresh() async {
    refreshCalls++;
    _token = 'fresh_tok';
    return null;
  }

  @override
  Future<String?> signIn({String loginHint = ''}) async => null;

  @override
  Future<String?> signOut() async => null;

  @override
  Future<String?> switchAccount({String accountId = ''}) async => null;
}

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

import 'dart:math' as math;

import 'package:aether_flutter/aether_annotations.dart';
import 'package:aether_flutter/three_live.dart';
import 'package:flutter/material.dart';

import 'global.dart';
import 'tutorial_header.dart';

class _BarChartPainter extends CustomPainter {
  final double bar1;
  final double bar2;
  final double bar3;

  const _BarChartPainter({
    required this.bar1,
    required this.bar2,
    required this.bar3,
  });

  @override
  void paint(Canvas canvas, Size size) {
    final gridPaint = Paint()
      ..color = const Color(0xFFE2E8F0)
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.0;

    canvas.drawLine(const Offset(0, 40), Offset(size.width, 40), gridPaint);
    canvas.drawLine(const Offset(0, 80), Offset(size.width, 80), gridPaint);
    canvas.drawLine(const Offset(0, 120), Offset(size.width, 120), gridPaint);

    final bluePaint = Paint()..color = const Color(0xFF3B82F6);
    final greenPaint = Paint()..color = const Color(0xFF10B981);
    final amberPaint = Paint()..color = const Color(0xFFF59E0B);

    canvas.drawRRect(
      RRect.fromRectAndRadius(
        Rect.fromLTWH(40, 160 - bar1, 40, bar1),
        const Radius.circular(4),
      ),
      bluePaint,
    );
    canvas.drawRRect(
      RRect.fromRectAndRadius(
        Rect.fromLTWH(120, 160 - bar2, 40, bar2),
        const Radius.circular(4),
      ),
      greenPaint,
    );
    canvas.drawRRect(
      RRect.fromRectAndRadius(
        Rect.fromLTWH(200, 160 - bar3, 40, bar3),
        const Radius.circular(4),
      ),
      amberPaint,
    );

    final curvePaint = Paint()
      ..color = const Color(0xFFEF4444)
      ..style = PaintingStyle.stroke
      ..strokeWidth = 3.0
      ..strokeCap = StrokeCap.round;

    final trendPath = Path()
      ..moveTo(60, 160 - bar1)
      ..cubicTo(100, 160 - bar1, 100, 160 - bar2, 140, 160 - bar2)
      ..cubicTo(180, 160 - bar2, 180, 160 - bar3, 220, 160 - bar3);
    canvas.drawPath(trendPath, curvePaint);
  }

  @override
  bool shouldRepaint(covariant _BarChartPainter oldDelegate) =>
      oldDelegate.bar1 != bar1 ||
      oldDelegate.bar2 != bar2 ||
      oldDelegate.bar3 != bar3;
}

/// A circle whose radius pulses with [radius] (a repeating `Tween`).
class _PulseCirclePainter extends CustomPainter {
  _PulseCirclePainter({required this.radius}) : super(repaint: radius);

  final Animation<double> radius;

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()..color = const Color(0xFF3B82F6);
    canvas.drawCircle(const Offset(150, 40), radius.value, paint);
  }

  @override
  bool shouldRepaint(covariant _PulseCirclePainter oldDelegate) => false;
}

/// A sine wave that travels one period per cycle of [animation]. While the
/// user presses and drags ([scrubX]), a cursor follows the wave and labels its
/// value.
class _WavePainter extends CustomPainter {
  _WavePainter(this.animation, {this.scrubX}) : super(repaint: animation);

  final Animation<double> animation;
  final double? scrubX;

  @override
  void paint(Canvas canvas, Size size) {
    final w = size.width;
    final h = size.height;
    final phase = animation.value * 2 * math.pi;
    final path = Path();
    for (var x = 0.0; x <= w; x += 6) {
      final y = h / 2 + math.sin(x * 0.05 + phase) * 32;
      if (x == 0) {
        path.moveTo(x, y);
      } else {
        path.lineTo(x, y);
      }
    }
    canvas.drawPath(
      path,
      Paint()
        ..color = const Color(0xFF10B981)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 2,
    );

    final scrub = scrubX;
    if (scrub == null) {
      return;
    }
    final cx = math.max(0.0, math.min(w, scrub));
    final cy = h / 2 + math.sin(cx * 0.05 + phase) * 32;
    canvas.drawLine(
      Offset(cx, 0),
      Offset(cx, h),
      Paint()
        ..color = const Color(0x9994A3B8)
        ..strokeWidth = 1,
    );
    canvas.drawCircle(
      Offset(cx, cy),
      5,
      Paint()..color = const Color(0xFF10B981),
    );
    final label = TextPainter(
      text: TextSpan(
        text: 'y = ${((h / 2 - cy) / 32).toStringAsFixed(2)}',
        style: const TextStyle(fontSize: 12, color: Color(0xFF64748B)),
      ),
      textDirection: TextDirection.ltr,
    )..layout();
    final flip = cx > w - 70;
    label.paint(canvas, Offset(flip ? cx - 8 - label.width : cx + 8, 4));
  }

  @override
  bool shouldRepaint(covariant _WavePainter oldDelegate) => false;
}

@Screen(
  title: 'Lesson 7: 2D and 3D graphics',
  description: 'Declarative vector paths, shapes, interactive charts, and 3D spatial canvas with AOT-compiled Three.js in Aether.',
)
class VectorCanvasScreen extends StatefulWidget {
  const VectorCanvasScreen({super.key});

  @override
  State<VectorCanvasScreen> createState() => _VectorCanvasScreenState();
}

class _VectorCanvasScreenState extends State<VectorCanvasScreen>
    with TickerProviderStateMixin {
  double bar1 = 60;
  double bar2 = 120;
  double bar3 = 90;

  /// 8 -> 22 -> 8 every 1.5 s.
  late final AnimationController _pulse = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 750),
  )..repeat(reverse: true);

  /// Where the user is scrubbing the wave, while they press.
  double? scrubX;

  /// One wave period every 2π/3 s.
  late final AnimationController _wave = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 2094),
  )..repeat();

  @override
  void dispose() {
    _pulse.dispose();
    _wave.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);

    return Scaffold(
      backgroundColor: theme.colorScheme.surfaceContainerLow,
      body: Column(
        children: [
          const TutorialHeader(
            prevPath: '06_gestures_animations',
            nextPath: '08_rich_third_party_views',
          ),
          Expanded(
            child: SingleChildScrollView(
              child: TutorialColumn(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  spacing: 16,
                  children: [
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 8,
                        children: [
                          Text(
                            'Lesson 7: 2D and 3D graphics',
                            style: theme.textTheme.headlineSmall,
                          ),
                          Text(
                            'Learn how to render declarative vector shapes (rectangles, grid lines, Bézier curves, and text) inside the native SVG component with reactive state bindings.',
                            style: theme.textTheme.bodyMedium,
                          ),
                        ],
                      ),
                    ),
                    Text(
                      'Declarative vector graphics',
                      style: theme.textTheme.titleLarge,
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.center,
                        spacing: 12,
                        children: [
                          Container(
                            width: 300,
                            height: 180,
                            decoration: BoxDecoration(
                              color: theme.colorScheme.surface,
                              borderRadius: kSubtleBorderRadius,
                              border: Border.all(
                                color: theme.colorScheme.outlineVariant,
                              ),
                            ),
                            child: CustomPaint(
                              key: const ValueKey('vector_svg'),
                              size: const Size(300, 180),
                              painter: _BarChartPainter(
                                bar1: bar1,
                                bar2: bar2,
                                bar3: bar3,
                              ),
                            ),
                          ),
                          SizedBox(
                            width: double.infinity,
                            child: Text(
                              'The declarative SVG engine generates vector shapes dynamically, reactively updated by state below.',
                              style: TextStyle(
                                fontSize: 12,
                                color: theme.colorScheme.onSurfaceVariant,
                                height: 1.5,
                              ),
                            ),
                          ),
                        ],
                      ),
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(
                            'Modify bar heights',
                            style: theme.textTheme.titleSmall,
                          ),
                          Row(
                            spacing: 16,
                            children: [
                              Expanded(
                                child: ElevatedButton(
                                  style: ElevatedButton.styleFrom(
                                    visualDensity: VisualDensity.compact,
                                    backgroundColor: const Color(0xFF2563EB),
                                    foregroundColor: Colors.white,
                                  ),
                                  onPressed: () {
                                    setState(() {
                                      bar1 = bar1 >= 140 ? 40 : bar1 + 20;
                                    });
                                  },
                                  child: const Text('+ Blue'),
                                ),
                              ),
                              Expanded(
                                child: ElevatedButton(
                                  style: ElevatedButton.styleFrom(
                                    visualDensity: VisualDensity.compact,
                                    backgroundColor: const Color(0xFF047857),
                                    foregroundColor: Colors.white,
                                  ),
                                  onPressed: () {
                                    setState(() {
                                      bar2 = bar2 >= 140 ? 40 : bar2 + 20;
                                    });
                                  },
                                  child: const Text('+ Green'),
                                ),
                              ),
                              Expanded(
                                child: ElevatedButton(
                                  style: ElevatedButton.styleFrom(
                                    visualDensity: VisualDensity.compact,
                                    backgroundColor: const Color(0xFFB45309),
                                    foregroundColor: Colors.white,
                                  ),
                                  onPressed: () {
                                    setState(() {
                                      bar3 = bar3 >= 140 ? 40 : bar3 + 20;
                                    });
                                  },
                                  child: const Text('+ Yellow'),
                                ),
                              ),
                            ],
                          ),
                        ],
                      ),
                    ),
                    Text(
                      'Animated canvas and SVG',
                      style: theme.textTheme.titleLarge,
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.center,
                        spacing: 12,
                        children: [
                          Container(
                            width: 300,
                            height: 80,
                            decoration: BoxDecoration(
                              color: theme.colorScheme.surface,
                              borderRadius: kSubtleBorderRadius,
                              border: Border.all(
                                color: theme.colorScheme.outlineVariant,
                              ),
                            ),
                            child: CustomPaint(
                              key: const ValueKey('pulse_svg'),
                              size: const Size(300, 80),
                              painter: _PulseCirclePainter(
                                radius: Tween<double>(
                                  begin: 8,
                                  end: 22,
                                ).animate(_pulse),
                              ),
                            ),
                          ),
                          Container(
                            width: 300,
                            height: 120,
                            decoration: BoxDecoration(
                              borderRadius: kSubtleBorderRadius,
                              border: Border.all(
                                color: theme.colorScheme.outlineVariant,
                              ),
                            ),
                            child: GestureDetector(
                              onPanDown: (d) =>
                                  setState(() => scrubX = d.localPosition.dx),
                              onPanUpdate: (d) =>
                                  setState(() => scrubX = d.localPosition.dx),
                              onPanEnd: (_) => setState(() => scrubX = null),
                              child: CustomPaint(
                                key: const ValueKey('wave_canvas'),
                                size: const Size(300, 120),
                                painter: _WavePainter(_wave, scrubX: scrubX),
                              ),
                            ),
                          ),
                          SizedBox(
                            width: double.infinity,
                            child: Text(
                              'Animated <svg> and immediate-mode <canvas> compile to shared AE2D binary display lists.',
                              style: TextStyle(
                                fontSize: 12,
                                color: theme.colorScheme.onSurfaceVariant,
                                height: 1.5,
                              ),
                            ),
                          ),
                        ],
                      ),
                    ),
                    Text(
                      'Declarative 3D spatial canvas',
                      style: theme.textTheme.titleLarge,
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Container(
                            width: double.infinity,
                            height: 220,
                            decoration: BoxDecoration(
                              color: theme.brightness == Brightness.dark
                                  ? const Color(0xFF0F172A)
                                  : const Color(0xFFF8FAFC),
                              borderRadius: kSubtleBorderRadius,
                              border: Border.all(
                                color: theme.colorScheme.outlineVariant,
                              ),
                            ),
                            child: ThreeLive(
                              key: const ValueKey('spatial_torus_canvas'),
                              autoRotate: true,
                              code: '''
  const geometry = new THREE.TorusKnotGeometry(0.8, 0.25, 100, 16);
  const material = new THREE.MeshStandardMaterial({ color: 0x6366f1, roughness: 0.3, metalness: 0.7 });
  const mesh = new THREE.Mesh(geometry, material);
  scene.add(mesh);
  const light = new THREE.DirectionalLight(0xffffff, 1.5);
  light.position.set(5, 10, 7);
  scene.add(light);
  ''',
                            ),
                          ),
                          SizedBox(
                            width: double.infinity,
                            child: Text(
                              'The <ThreeLive> native view renders procedural Three.js scene graphs across Web (<three-live> WebGL2/WebXR), Android (Filament), and iOS (RealityKit).',
                              style: TextStyle(
                                fontSize: 12,
                                color: theme.colorScheme.onSurfaceVariant,
                                height: 1.5,
                              ),
                            ),
                          ),
                        ],
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

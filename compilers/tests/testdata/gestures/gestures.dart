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

// Cross-dialect gestures fixture (gestures_parity_test.rs).
import 'package:aether_flutter/gestures.dart';
import 'package:flutter/material.dart';

class Gestures extends StatefulWidget {
  const Gestures({super.key});
  @override
  State<Gestures> createState() => _GesturesState();
}

class _GesturesState extends State<Gestures> {
  double offsetX = 0.0;
  double scale = 1.0;
  int page = 0;

  @override
  Widget build(BuildContext context) {
    return DragPhysics(
      minX: -600,
      maxX: 0,
      behavior: BoundsBehavior.rubberBand,
      snapPointsX: const [0, -300, -600],
      snapIndexKey: 'page',
      child: GestureDetector(
        onPanUpdate: (d) => setState(() => offsetX += d.delta.dx),
        onScaleUpdate: (d) => setState(() => scale = d.scale.clamp(0.5, 4.0)),
        child: Text('Pager $page'),
      ),
    );
  }
}

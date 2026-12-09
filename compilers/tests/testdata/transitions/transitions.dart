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

// Cross-dialect transitions fixture (transitions_parity_test.rs). Flutter's implicit
// animations take curves, not springs, and it has no mount / unmount transition for a widget a
// condition inserts, so only "Fade" is shared.
import 'package:flutter/material.dart';

class Transitions extends StatefulWidget {
  const Transitions({super.key});
  @override
  State<Transitions> createState() => _TransitionsState();
}

class _TransitionsState extends State<Transitions> {
  bool on = false;

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        AnimatedOpacity(
          opacity: on ? 1.0 : 0.4,
          duration: const Duration(milliseconds: 300),
          curve: Curves.easeInOut,
          child: const Text('Fade'),
        ),
        ElevatedButton(
          onPressed: () => setState(() => on = !on),
          child: const Text('Toggle'),
        ),
      ],
    );
  }
}

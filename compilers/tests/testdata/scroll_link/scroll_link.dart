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

// Cross-dialect scroll-link fixture (scroll_link_parity_test.rs).
import 'package:flutter/material.dart';

class ScrollLink extends StatefulWidget {
  const ScrollLink({super.key});
  @override
  State<ScrollLink> createState() => _ScrollLinkState();
}

class _ScrollLinkState extends State<ScrollLink> {
  final _feed = ScrollController();
  double offset = 0;

  @override
  void initState() {
    super.initState();
    _feed.addListener(() => setState(() => offset = _feed.offset));
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        Opacity(opacity: 1 - offset / 200, child: const Text('Header')),
        SingleChildScrollView(
          controller: _feed,
          child: const Column(children: [Text('Row 1'), Text('Row 2')]),
        ),
      ],
    );
  }
}

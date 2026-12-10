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

// Cross-dialect collapsing header fixture (collapsing_header_parity_test.rs): an inbox whose
// large title collapses to the toolbar row as the message list scrolls, with a search action.
import 'package:flutter/material.dart';

class Inbox extends StatelessWidget {
  const Inbox({super.key});

  static const messages = ['Lunch?', 'Build is green', 'Slides attached'];

  @override
  Widget build(BuildContext context) {
    return CustomScrollView(
      slivers: [
        SliverAppBar.large(
          title: const Text('Inbox'),
          actions: [
            ElevatedButton(onPressed: () {}, child: const Text('Search')),
          ],
        ),
        SliverList.list(children: [for (final m in messages) Text(m)]),
      ],
    );
  }
}

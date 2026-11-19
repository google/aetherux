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

// Stock `package:video_player` as the Flutter compiler lowers it. Type-checked
// against the real package and compiled by the compiler's unit tests.

import 'package:flutter/material.dart';
import 'package:video_player/video_player.dart';

class StockVideoPlayerScreen extends StatefulWidget {
  const StockVideoPlayerScreen({super.key});

  @override
  State<StockVideoPlayerScreen> createState() => _StockVideoPlayerScreenState();
}

class _StockVideoPlayerScreenState extends State<StockVideoPlayerScreen> {
  late final VideoPlayerController _clip =
      VideoPlayerController.networkUrl(
          Uri.parse('https://example.com/media/clip.mp4'),
        )
        ..initialize()
        ..setLooping(true);

  @override
  void dispose() {
    _clip.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 8,
      children: [
        AspectRatio(
          aspectRatio: 16 / 9,
          child: VideoPlayer(_clip, key: const ValueKey('clip')),
        ),
        Row(
          spacing: 8,
          children: [
            FilledButton(
              onPressed: () => _clip.play(),
              child: const Text('Play'),
            ),
            OutlinedButton(
              onPressed: () => _clip.pause(),
              child: const Text('Pause'),
            ),
            TextButton(
              onPressed: () => _clip.seekTo(Duration.zero),
              child: const Text('Restart'),
            ),
          ],
        ),
      ],
    );
  }
}

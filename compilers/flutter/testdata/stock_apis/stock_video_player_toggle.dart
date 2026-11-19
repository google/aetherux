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

// The `package:video_player` README form: a `late` controller created and
// initialized in `initState`, and a play / pause toggle reading
// `value.isPlaying`. Type-checked against the real package and compiled by the
// compiler's unit tests.

import 'package:flutter/material.dart';
import 'package:video_player/video_player.dart';

class StockVideoToggleScreen extends StatefulWidget {
  const StockVideoToggleScreen({super.key});

  @override
  State<StockVideoToggleScreen> createState() => _StockVideoToggleScreenState();
}

class _StockVideoToggleScreenState extends State<StockVideoToggleScreen> {
  late VideoPlayerController _controller;

  @override
  void initState() {
    super.initState();
    _controller =
        VideoPlayerController.networkUrl(
            Uri.parse('https://example.com/media/bee.mp4'),
          )
          ..initialize().then((_) {
            setState(() {});
          });
    _controller.setLooping(true);
  }

  @override
  void dispose() {
    _controller.dispose();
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
          child: VideoPlayer(_controller, key: const ValueKey('bee')),
        ),
        IconButton(
          onPressed: () {
            setState(() {
              _controller.value.isPlaying
                  ? _controller.pause()
                  : _controller.play();
            });
          },
          icon: Icon(
            _controller.value.isPlaying ? Icons.pause : Icons.play_arrow,
          ),
        ),
      ],
    );
  }
}

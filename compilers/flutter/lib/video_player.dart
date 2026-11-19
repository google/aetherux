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

/// Signature-accurate subset of `package:video_player/video_player.dart`.
///
/// A `State` field `VideoPlayerController.networkUrl(Uri.parse(url))` (optionally
/// cascaded with `..initialize()`, `..setLooping(true)`, `..setVolume(0)`,
/// `..play()`) shown by `VideoPlayer(controller)` lowers to the Aether native
/// video player without built-in controls; drive it with `controller.play()` /
/// `pause()` / `seekTo(...)` / `setPlaybackSpeed(...)`, or use Aether's
/// `VideoView` (`package:aether_flutter/media.dart`) for platform controls,
/// a poster, and media sessions.
library video_player;

import 'widgets.dart';

class VideoPlayerController {
  final Uri? url;
  final String dataSource;

  VideoPlayerController.networkUrl(
    Uri this.url, {
    Map<String, String> httpHeaders = const <String, String>{},
  }) : dataSource = '';

  Future<void> initialize() async {}
  Future<void> play() async {}
  Future<void> pause() async {}
  Future<void> seekTo(Duration position) async {}
  Future<void> setLooping(bool looping) async {}
  Future<void> setVolume(double volume) async {}
  Future<void> setPlaybackSpeed(double speed) async {}
  Future<void> dispose() async {}
}

class VideoPlayer extends Widget {
  final VideoPlayerController controller;

  const VideoPlayer(this.controller, {super.key});
}

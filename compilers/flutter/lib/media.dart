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

/// Aether native media players (`package:aether_flutter/media.dart`).
///
/// Platform video and audio players with built-in controls (AVPlayer, ExoPlayer,
/// HTML5 media). Size them with a parent `SizedBox` / `AspectRatio`.
library aether_media;

import 'widgets.dart';

enum AudioPreload { none, metadata, auto }

/// Whether a video may continue in a floating picture-in-picture window.
/// `manual`: only after [VideoViewController.enterPictureInPicture];
/// `auto`: also when the app goes to the background while it plays.
enum PictureInPictureMode { disabled, manual, auto }

/// Now-playing metadata shown on the lock screen, notification, and remote
/// controls (`audio_service`'s `MediaItem` shape).
class MediaMetadata {
  final String title;
  final String? artist;
  final String? album;
  final Uri? artUri;
  final Duration? duration;

  const MediaMetadata({
    required this.title,
    this.artist,
    this.album,
    this.artUri,
    this.duration,
  });
}

/// Controls a [VideoView] / [AudioView] it is passed to as `controller:`
/// (`video_player`'s `VideoPlayerController` shape). Hold one in a `State`
/// field: `final _player = VideoViewController();`.
class VideoViewController {
  VideoViewController();
  Future<void> play() async {}
  Future<void> pause() async {}
  Future<void> seekTo(Duration position) async {}
  Future<void> setVolume(double volume) async {}
  Future<void> setPlaybackSpeed(double speed) async {}
  Future<void> enterPictureInPicture() async {}
  Future<void> exitPictureInPicture() async {}
  Future<void> requestRemotePlayback() async {}
  void dispose() {}
}

class AudioViewController extends VideoViewController {
  AudioViewController();
}

class VideoView extends Widget {
  final String url;
  final String? posterUrl;
  final bool showControls;
  final bool playsInline;
  final bool autoplay;
  final bool loop;
  final bool muted;
  final VideoViewController? controller;
  final MediaMetadata? mediaMetadata;
  final bool allowBackgroundPlayback;
  final PictureInPictureMode pictureInPicture;
  final bool allowRemotePlayback;
  final void Function()? onNextTrack;
  final void Function()? onPreviousTrack;

  /// Playback started, paused, or reached the end (as `onPlay` / `onPause` / `onEnded` on web).
  final void Function()? onPlay;
  final void Function()? onPause;
  final void Function()? onEnded;

  const VideoView({
    super.key,
    required this.url,
    this.posterUrl,
    this.showControls = true,
    this.playsInline = true,
    this.autoplay = false,
    this.loop = false,
    this.muted = false,
    this.controller,
    this.mediaMetadata,
    this.allowBackgroundPlayback = false,
    this.pictureInPicture = PictureInPictureMode.disabled,
    this.allowRemotePlayback = false,
    this.onNextTrack,
    this.onPreviousTrack,
    this.onPlay,
    this.onPause,
    this.onEnded,
  });
}

class AudioView extends Widget {
  final String url;
  final bool showControls;
  final AudioPreload preload;

  final VideoViewController? controller;
  final MediaMetadata? mediaMetadata;
  final bool allowBackgroundPlayback;
  final void Function()? onNextTrack;
  final void Function()? onPreviousTrack;

  const AudioView({
    super.key,
    required this.url,
    this.showControls = true,
    this.preload = AudioPreload.metadata,
    this.controller,
    this.mediaMetadata,
    this.allowBackgroundPlayback = false,
    this.onNextTrack,
    this.onPreviousTrack,
  });
}

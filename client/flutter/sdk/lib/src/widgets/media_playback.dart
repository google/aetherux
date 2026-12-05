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

import 'dart:collection';
import 'dart:math' as math;

import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

import '../ffi/upb_node.g.dart';
import 'node_style.dart';
import 'runtime_controller.dart';

/// Animation and media playback state (`STATE_SEMANTICS.md` §16,
/// `core/src/playback.rs`).
enum PlaybackState {
  /// Advancing with the frame clock.
  playing,

  /// Holding the current frame without advancing.
  paused,

  /// Resting at the start of the range (`progress_start` or `progress_end`).
  stopped;

  /// Parses the wire spelling (`"playing"`, `"paused"`, `"stopped"`),
  /// defaulting unrecognized strings to [stopped] (`core/src/playback.rs`).
  static PlaybackState parse(String raw) {
    return switch (raw.trim()) {
      'playing' || 'PLAYING' || 'play' => PlaybackState.playing,
      'paused' || 'PAUSED' || 'pause' => PlaybackState.paused,
      _ => PlaybackState.stopped,
    };
  }
}

/// One frame's playback inputs (`core/src/playback.rs`).
final class PlaybackInputs {
  /// Creates playback inputs for a single frame.
  const PlaybackInputs({
    this.tMs = 0.0,
    this.durationMs = 0.0,
    this.progress,
    this.progressStart = 0.0,
    this.progressEnd = 1.0,
    this.speed = 1.0,
    this.state = PlaybackState.stopped,
    this.looping = false,
  });

  /// Monotonic clock in milliseconds.
  final double tMs;

  /// Total duration (`progress` `0..1`) at `speed == 1.0` in milliseconds.
  final double durationMs;

  /// Optional scrubbed position overriding playback.
  final double? progress;

  /// Normalized range start (`[0, 1]`).
  final double progressStart;

  /// Normalized range end (`[progressStart, 1]`).
  final double progressEnd;

  /// Playback rate multiplier (negative plays in reverse).
  final double speed;

  /// Active playback state.
  final PlaybackState state;

  /// Whether playback wraps around the range when reaching the end.
  final bool looping;
}

/// Resolved playback frame (`core/src/playback.rs`).
final class PlaybackFrame {
  /// Creates a resolved playback frame.
  const PlaybackFrame({
    required this.progress,
    required this.playing,
    required this.completed,
    required this.stopped,
    required this.loops,
  });

  /// Normalized position to render in `[progressStart, progressEnd]`.
  final double progress;

  /// Whether playback is actively advancing.
  final bool playing;

  /// Whether non-looping playback reached the end of the range for its direction.
  final bool completed;

  /// Whether playback is in the stopped state.
  final bool stopped;

  /// Completed passes through the range while looping (`u32` wrapping).
  final int loops;

  @override
  String toString() =>
      'PlaybackFrame(progress: $progress, playing: $playing, '
      'completed: $completed, stopped: $stopped, loops: $loops)';
}

/// Stateful playback integrator mirroring `core/src/playback.rs` and verified
/// against `conformance/testdata/playback_corpus.json`.
final class Playback {
  static const double _rangeEps = 1e-6;
  static const double _scrubEps = 1e-4;

  /// Clock value at the previous frame (`null` before the first frame).
  double? lastTMs;

  /// Normalized position in `[0, 1]`.
  double progress = 0.0;

  /// Whether [progress] has been placed at the initial range bound yet.
  bool initialized = false;

  /// Completed loop count (`u32`).
  int loops = 0;

  /// Whether playback was ticking on the previous frame.
  bool lastTicking = false;

  /// Speed on the previous frame (intervals integrate at the previous speed).
  double lastSpeed = 0.0;

  static double _finiteOr(double v, double fallback) =>
      v.isFinite ? v : fallback;

  /// Advances to [inputs.tMs] and returns the resolved [PlaybackFrame].
  PlaybackFrame advance(PlaybackInputs inputs) {
    final pStart = _finiteOr(inputs.progressStart, 0.0).clamp(0.0, 1.0);
    final pEnd = _finiteOr(inputs.progressEnd, 1.0).clamp(pStart, 1.0);
    final speed = _finiteOr(inputs.speed, 1.0);
    final tMs = inputs.tMs;

    if (inputs.state == PlaybackState.stopped) {
      lastTMs = tMs;
      progress = 0.0;
      initialized = false;
      loops = 0;
      lastTicking = false;
      lastSpeed = 0.0;
      return PlaybackFrame(
        progress: speed < 0.0 ? pEnd : pStart,
        playing: false,
        completed: false,
        stopped: true,
        loops: 0,
      );
    }

    final scrubbed = inputs.progress;
    if (scrubbed != null && scrubbed.isFinite) {
      final eff = scrubbed.clamp(pStart, pEnd);
      progress = eff;
      initialized = true;
      lastTMs = tMs;
      lastTicking = false;
      final completed = speed < 0.0
          ? eff <= pStart + _scrubEps
          : eff >= pEnd - _scrubEps;
      return PlaybackFrame(
        progress: eff,
        playing: false,
        completed: completed,
        stopped: false,
        loops: 0,
      );
    }

    final durationMs = _finiteOr(inputs.durationMs, 0.0);
    if (durationMs <= 0.0) {
      return PlaybackFrame(
        progress: pStart,
        playing: false,
        completed: false,
        stopped: false,
        loops: 0,
      );
    }

    final span = pEnd - pStart;
    if (span * durationMs <= _rangeEps) {
      return PlaybackFrame(
        progress: speed < 0.0 ? pStart : pEnd,
        playing: false,
        completed: true,
        stopped: false,
        loops: 0,
      );
    }

    final ticking = inputs.state == PlaybackState.playing && speed != 0.0;
    if (!initialized) {
      progress = speed < 0.0 ? pEnd : pStart;
      initialized = true;
      loops = 0;
    }

    final prevT = lastTMs;
    final dtMs = (prevT != null && tMs.isFinite && tMs > prevT)
        ? (tMs - prevT)
        : 0.0;
    lastTMs = tMs;
    final wasTicking = lastTicking;
    final dtSpeed = lastSpeed;
    lastTicking = ticking;
    lastSpeed = speed;

    var p = progress.clamp(pStart, pEnd);
    if (wasTicking && dtMs > 0.0) {
      p += dtMs * dtSpeed / durationMs;
      if (inputs.looping) {
        final rel = (p - pStart) / span;
        final wraps = rel.floorToDouble();
        if (wraps != 0.0) {
          final addLoops = wraps
              .abs()
              .clamp(0.0, 0xFFFFFFFF.toDouble())
              .toInt();
          loops = (loops + addLoops) & 0xFFFFFFFF;
        }
        p = pStart + (rel - wraps) * span;
      } else {
        p = p.clamp(pStart, pEnd);
      }
    }
    progress = p;
    final completed =
        !inputs.looping &&
        (speed < 0.0 ? p <= pStart + _rangeEps : p >= pEnd - _rangeEps);
    return PlaybackFrame(
      progress: p,
      playing: ticking && !completed,
      completed: completed,
      stopped: false,
      loops: loops,
    );
  }
}

/// Clamped Picture-in-Picture mode (`MediaPipPolicy`, `core/src/media_session.rs`).
enum PipMode {
  /// Never enters Picture-in-Picture.
  never,

  /// Enters Picture-in-Picture only on `MEDIA_COMMAND_ENTER_PIP`.
  manual,

  /// Enters Picture-in-Picture automatically when backgrounded while playing as
  /// the session owner.
  auto;

  /// Converts a `MediaPipPolicy` wire number (`1 = manual`, `2 = auto`).
  static PipMode fromNumber(int n) => switch (n) {
    1 => PipMode.manual,
    2 => PipMode.auto,
    _ => PipMode.never,
  };

  /// Parses the corpus/wire string (`"manual"`, `"auto"`).
  static PipMode parse(String s) => switch (s.trim()) {
    'manual' => PipMode.manual,
    'auto' => PipMode.auto,
    _ => PipMode.never,
  };
}

/// Capabilities of a mounted media node after clamping to route trust and
/// policy (`core/src/media_session.rs`).
final class MediaNodeCaps {
  /// Creates media node capabilities.
  const MediaNodeCaps({
    this.session = false,
    this.backgroundAudio = false,
    this.pip = PipMode.never,
    this.video = true,
  });

  /// Whether the node has `media_session` on a trusted route and may own the
  /// app's media session.
  final bool session;

  /// Whether the node may keep playing audio in the background while owning the
  /// session.
  final bool backgroundAudio;

  /// Picture-in-Picture policy.
  final PipMode pip;

  /// Whether this node is a `VIDEO` element (only video enters PiP).
  final bool video;
}

/// Input event to [MediaSessionArbiter] (`core/src/media_session.rs`).
sealed class MediaSessionEvent {
  const MediaSessionEvent();

  /// A media node mounted or updated its capabilities.
  const factory MediaSessionEvent.mount({
    required String id,
    required MediaNodeCaps caps,
  }) = MediaMountEvent;

  /// The node started playing (`onPlay`).
  const factory MediaSessionEvent.play({
    required String id,
    required bool muted,
  }) = MediaPlayEvent;

  /// The node paused or ended.
  const factory MediaSessionEvent.pause({required String id}) = MediaPauseEvent;

  /// The node was muted or unmuted.
  const factory MediaSessionEvent.setMuted({
    required String id,
    required bool muted,
  }) = MediaSetMutedEvent;

  /// The node unmounted, optionally transferring ownership to [movedTo] via
  /// `shared_element_tag`.
  const factory MediaSessionEvent.unmount({
    required String id,
    String? movedTo,
  }) = MediaUnmountEvent;

  /// Remote, headset, or lock-screen media command.
  const factory MediaSessionEvent.remote() = MediaRemoteEvent;

  /// App moved to the background.
  const factory MediaSessionEvent.background() = MediaBackgroundEvent;

  /// App returned to the foreground.
  const factory MediaSessionEvent.foreground() = MediaForegroundEvent;

  /// Platform reported that [id] entered or exited Picture-in-Picture.
  const factory MediaSessionEvent.pipChanged({
    required String id,
    required bool active,
  }) = MediaPipChangedEvent;
}

/// Mount event for [MediaSessionArbiter].
final class MediaMountEvent extends MediaSessionEvent {
  /// Creates a mount event.
  const MediaMountEvent({required this.id, required this.caps});

  /// Node identifier.
  final String id;

  /// Clamped media capabilities.
  final MediaNodeCaps caps;
}

/// Play event for [MediaSessionArbiter].
final class MediaPlayEvent extends MediaSessionEvent {
  /// Creates a play event.
  const MediaPlayEvent({required this.id, required this.muted});

  /// Node identifier.
  final String id;

  /// Whether playback is currently muted.
  final bool muted;
}

/// Pause event for [MediaSessionArbiter].
final class MediaPauseEvent extends MediaSessionEvent {
  /// Creates a pause event.
  const MediaPauseEvent({required this.id});

  /// Node identifier.
  final String id;
}

/// Mute state change event for [MediaSessionArbiter].
final class MediaSetMutedEvent extends MediaSessionEvent {
  /// Creates a mute event.
  const MediaSetMutedEvent({required this.id, required this.muted});

  /// Node identifier.
  final String id;

  /// Whether the node is now muted.
  final bool muted;
}

/// Unmount event for [MediaSessionArbiter].
final class MediaUnmountEvent extends MediaSessionEvent {
  /// Creates an unmount event.
  const MediaUnmountEvent({required this.id, this.movedTo});

  /// Node identifier being unmounted.
  final String id;

  /// Optional replacement node identifier (`shared_element_tag` handoff).
  final String? movedTo;
}

/// Remote control command event for [MediaSessionArbiter].
final class MediaRemoteEvent extends MediaSessionEvent {
  /// Creates a remote event.
  const MediaRemoteEvent();
}

/// App background transition event for [MediaSessionArbiter].
final class MediaBackgroundEvent extends MediaSessionEvent {
  /// Creates a background event.
  const MediaBackgroundEvent();
}

/// App foreground transition event for [MediaSessionArbiter].
final class MediaForegroundEvent extends MediaSessionEvent {
  /// Creates a foreground event.
  const MediaForegroundEvent();
}

/// Picture-in-Picture state change event for [MediaSessionArbiter].
final class MediaPipChangedEvent extends MediaSessionEvent {
  /// Creates a PiP change event.
  const MediaPipChangedEvent({required this.id, required this.active});

  /// Node identifier.
  final String id;

  /// Whether Picture-in-Picture is now active.
  final bool active;
}

/// Resulting platform actions after one [MediaSessionArbiter.step]
/// (`core/src/media_session.rs`).
final class MediaSessionStep {
  /// Creates a media session step outcome.
  const MediaSessionStep({
    this.owner,
    this.pause = const <String>[],
    this.enterPip,
    this.exitPip,
    this.route,
  });

  /// Session owner after the step (`null` when no node owns the session).
  final String? owner;

  /// Sorted, deduplicated node IDs that must be paused.
  final List<String> pause;

  /// Node ID that should enter Picture-in-Picture.
  final String? enterPip;

  /// Node ID that should exit Picture-in-Picture.
  final String? exitPip;

  /// Target node ID for a [MediaRemoteEvent] command.
  final String? route;

  @override
  String toString() =>
      'MediaSessionStep(owner: $owner, pause: $pause, '
      'enterPip: $enterPip, exitPip: $exitPip, route: $route)';
}

final class _ArbiterNodeState {
  MediaNodeCaps caps = const MediaNodeCaps();
  bool playing = false;
  bool muted = false;
  bool pip = false;
}

/// Media session ownership state machine (`STATE_SEMANTICS.md` §23,
/// `core/src/media_session.rs`) verified against
/// `conformance/testdata/media_session_corpus.json`.
final class MediaSessionArbiter {
  final SplayTreeMap<String, _ArbiterNodeState> _nodes =
      SplayTreeMap<String, _ArbiterNodeState>();
  String? _owner;
  bool _background = false;

  /// Current session owner node ID (`null` when unclaimed).
  String? get owner => _owner;

  /// Whether [id] is currently in Picture-in-Picture.
  bool inPip(String id) => _nodes[id]?.pip ?? false;

  /// Applies [event] and returns the resulting [MediaSessionStep].
  MediaSessionStep step(MediaSessionEvent event) {
    final pause = <String>[];
    String? enterPip;
    String? exitPip;
    String? route;

    switch (event) {
      case MediaMountEvent(:final id, :final caps):
        final node = _nodes.putIfAbsent(id, _ArbiterNodeState.new);
        node.caps = caps;
        if (!caps.session && _owner == id) {
          _owner = null;
          if (node.pip) {
            exitPip = id;
          }
        }
      case MediaPlayEvent(:final id, :final muted):
        final node = _nodes.putIfAbsent(id, _ArbiterNodeState.new);
        node.playing = true;
        node.muted = muted;
        exitPip = _claim(id, pause) ?? exitPip;
        _enforceBackground(id, pause);
      case MediaSetMutedEvent(:final id, :final muted):
        final node = _nodes[id];
        if (node == null) {
          return _finish(
            pause: pause,
            enterPip: enterPip,
            exitPip: exitPip,
            route: route,
          );
        }
        node.muted = muted;
        if (node.playing) {
          exitPip = _claim(id, pause) ?? exitPip;
        }
      case MediaPauseEvent(:final id):
        final node = _nodes[id];
        if (node != null) {
          node.playing = false;
        }
      case MediaUnmountEvent(:final id, :final movedTo):
        final gone = _nodes.remove(id);
        if (gone == null) {
          return _finish(
            pause: pause,
            enterPip: enterPip,
            exitPip: exitPip,
            route: route,
          );
        }
        final target =
            (movedTo != null && movedTo != id && _nodes.containsKey(movedTo))
            ? movedTo
            : null;
        if (_owner == id) {
          if (target != null && _nodes[target]!.caps.session) {
            final next = _nodes[target]!;
            next.playing = next.playing || gone.playing;
            next.muted = gone.muted;
            next.pip = next.pip || gone.pip;
            _owner = target;
          } else {
            _owner = null;
            if (gone.pip) {
              exitPip = id;
            }
          }
        } else if (gone.pip) {
          exitPip = id;
        }
      case MediaRemoteEvent():
        route = _owner;
      case MediaBackgroundEvent():
        _background = true;
        final currentOwner = _owner;
        for (final entry in _nodes.entries) {
          final id = entry.key;
          final node = entry.value;
          if (!node.playing || node.pip) {
            continue;
          }
          final isOwner = currentOwner == id;
          if (isOwner && node.caps.video && node.caps.pip == PipMode.auto) {
            enterPip = id;
          } else if (!(isOwner && node.caps.backgroundAudio)) {
            node.playing = false;
            pause.add(id);
          }
        }
      case MediaForegroundEvent():
        _background = false;
      case MediaPipChangedEvent(:final id, :final active):
        final node = _nodes[id];
        if (node != null) {
          node.pip = active && node.caps.pip != PipMode.never;
          if (!active &&
              _background &&
              node.playing &&
              !(_owner == id && node.caps.backgroundAudio)) {
            node.playing = false;
            pause.add(id);
          }
        }
    }

    return _finish(
      pause: pause,
      enterPip: enterPip,
      exitPip: exitPip,
      route: route,
    );
  }

  String? _claim(String id, List<String> pause) {
    final node = _nodes[id];
    if (node == null || !node.caps.session || node.muted || _owner == id) {
      return null;
    }
    final prev = _owner;
    _owner = id;
    String? exitPip;
    if (prev != null) {
      final p = _nodes[prev];
      if (p != null) {
        if (p.playing) {
          p.playing = false;
          pause.add(prev);
        }
        if (p.pip) {
          exitPip = prev;
        }
      }
    }
    return exitPip;
  }

  void _enforceBackground(String id, List<String> pause) {
    if (!_background) {
      return;
    }
    final isOwner = _owner == id;
    final node = _nodes[id];
    if (node == null) {
      return;
    }
    if (!node.pip && !(isOwner && node.caps.backgroundAudio)) {
      node.playing = false;
      pause.add(id);
    }
  }

  MediaSessionStep _finish({
    required List<String> pause,
    required String? enterPip,
    required String? exitPip,
    required String? route,
  }) {
    final sortedPause = SplayTreeSet<String>.of(pause).toList(growable: false);
    return MediaSessionStep(
      owner: _owner,
      pause: sortedPause,
      enterPip: enterPip,
      exitPip: exitPip,
      route: route,
    );
  }
}

/// Now-playing metadata (`UINode.media_session`, `STATE_SEMANTICS.md` §23).
final class MediaSessionMetadata {
  /// Creates media session metadata.
  const MediaSessionMetadata({
    required this.title,
    required this.artist,
    required this.album,
    required this.artworkUrl,
    required this.durationSeconds,
  });

  /// Track or video title.
  final String title;

  /// Artist or channel name.
  final String artist;

  /// Album or series name.
  final String album;

  /// Artwork image URL (`safe_image_url` policy applies).
  final String artworkUrl;

  /// Declared duration in seconds (`0` when unknown or live).
  final double durationSeconds;
}

/// Reads `UINode.media_session` from [node] (`null` when unset).
MediaSessionMetadata? readAetherMediaSessionMetadata(
  int viewportPtr,
  UpbNode node,
) {
  if (viewportPtr == 0 || !node.isValid || !node.hasMediaSession(viewportPtr)) {
    return null;
  }
  return MediaSessionMetadata(
    title: node.mediaSessionTitle(viewportPtr),
    artist: node.mediaSessionArtist(viewportPtr),
    album: node.mediaSessionAlbum(viewportPtr),
    artworkUrl: node.mediaSessionArtworkUrl(viewportPtr),
    durationSeconds: node.mediaSessionDurationSeconds(viewportPtr),
  );
}

/// Reads and clamps [MediaNodeCaps] for [node] under [isTrusted].
MediaNodeCaps readAetherMediaNodeCaps(
  int viewportPtr,
  UpbNode node, {
  required bool isTrusted,
  required bool isVideo,
  bool allowBackgroundAudioPolicy = true,
  bool allowPipPolicy = true,
}) {
  if (viewportPtr == 0 || !node.isValid) {
    return MediaNodeCaps(video: isVideo);
  }
  final hasSession = isTrusted && node.hasMediaSession(viewportPtr);
  final bgPolicy =
      MediaBackgroundPolicy.fromValue(node.mediaBackground(viewportPtr)) ??
      MediaBackgroundPolicy.unspecified;
  final pipPolicy =
      MediaPipPolicy.fromValue(node.mediaPip(viewportPtr)) ??
      MediaPipPolicy.unspecified;

  final backgroundAudio =
      hasSession &&
      allowBackgroundAudioPolicy &&
      bgPolicy == MediaBackgroundPolicy.audio;
  final pipMode = (!isTrusted || !isVideo || !allowPipPolicy)
      ? PipMode.never
      : switch (pipPolicy) {
          MediaPipPolicy.manual => PipMode.manual,
          MediaPipPolicy.auto => hasSession ? PipMode.auto : PipMode.manual,
          _ => PipMode.never,
        };
  return MediaNodeCaps(
    session: hasSession,
    backgroundAudio: backgroundAudio,
    pip: pipMode,
    video: isVideo,
  );
}

/// Maps `UINode.media_object_fit` (`"contain"`, `"cover"`, `"fill"`, `"none"`,
/// `"scale-down"`) to a Flutter [BoxFit].
BoxFit resolveAetherMediaObjectFit(String raw) {
  return switch (raw.trim().toLowerCase()) {
    'cover' => BoxFit.cover,
    'fill' => BoxFit.fill,
    'none' => BoxFit.none,
    'scale-down' || 'scaledown' => BoxFit.scaleDown,
    'contain' || '' => BoxFit.contain,
    _ => BoxFit.contain,
  };
}

/// Resolved media configuration read from a `VIDEO` or `AUDIO` [UpbNode].
final class MediaConfig {
  /// Creates a resolved media configuration.
  const MediaConfig({
    required this.nodeId,
    required this.src,
    required this.poster,
    required this.autoPlay,
    required this.muted,
    required this.loop,
    required this.objectFit,
    required this.controlsVisible,
    required this.playsInline,
    required this.preload,
    required this.playbackRate,
    required this.remotePlayback,
    required this.backgroundPolicy,
    required this.pipPolicy,
    required this.sessionMetadata,
    required this.caps,
  });

  /// Effective node identifier (`UINode.id` or `"h_<handle>"`).
  final String nodeId;

  /// Resolved media source URL (`media_src` falling back to `url`).
  final String src;

  /// Optional poster frame URL (`media_poster`).
  final String poster;

  /// Whether playback starts automatically on mount (`media_auto_play`).
  final bool autoPlay;

  /// Whether audio is initially muted (`media_muted`).
  final bool muted;

  /// Whether playback loops (`media_loop`).
  final bool loop;

  /// Video frame scaling mode (`media_object_fit`).
  final BoxFit objectFit;

  /// Whether native transport controls are shown (`media_controls_visible`).
  final bool controlsVisible;

  /// Whether video plays inline rather than fullscreen (`plays_inline`).
  final bool playsInline;

  /// Preload buffering hint (`media_preload`).
  final MediaPreload preload;

  /// Playback rate multiplier (`media_playback_rate`, clamped to `[0.25, 4.0]`).
  final double playbackRate;

  /// Whether AirPlay / Cast / Remote Playback is allowed (`media_remote_playback`).
  final bool remotePlayback;

  /// Background playback policy (`media_background`).
  final MediaBackgroundPolicy backgroundPolicy;

  /// Picture-in-Picture policy (`media_pip`).
  final MediaPipPolicy pipPolicy;

  /// Optional now-playing metadata (`media_session`).
  final MediaSessionMetadata? sessionMetadata;

  /// Clamped media session capabilities.
  final MediaNodeCaps caps;
}

/// Resolves [MediaConfig] for a `VIDEO` or `AUDIO` [node].
MediaConfig resolveAetherMediaConfig(
  int viewportPtr,
  UpbNode node, {
  required bool isTrusted,
  required bool isVideo,
}) {
  final rawId = node.id(viewportPtr);
  final nodeId = rawId.isNotEmpty ? rawId : 'h_${node.handle}';
  final mediaSrc = node.mediaSrc(viewportPtr);
  final src = mediaSrc.isNotEmpty ? mediaSrc : node.url(viewportPtr);
  final poster = node.mediaPoster(viewportPtr);
  final autoPlay = node.mediaAutoPlay(viewportPtr);
  final muted = node.mediaMuted(viewportPtr);
  final loop = node.mediaLoop(viewportPtr);
  final objectFit = resolveAetherMediaObjectFit(
    node.mediaObjectFit(viewportPtr),
  );
  final controlsVisible =
      !node.hasMediaControlsVisible(viewportPtr) ||
      node.mediaControlsVisible(viewportPtr);
  final playsInline =
      !node.hasPlaysInline(viewportPtr) || node.playsInline(viewportPtr);
  final preload =
      MediaPreload.fromValue(node.mediaPreload(viewportPtr)) ??
      MediaPreload.unspecified;
  final rawRate = node.hasMediaPlaybackRate(viewportPtr)
      ? node.mediaPlaybackRate(viewportPtr)
      : 1.0;
  final playbackRate = (rawRate.isFinite && rawRate > 0.0)
      ? rawRate.clamp(0.25, 4.0)
      : 1.0;
  final remotePlayback = node.mediaRemotePlayback(viewportPtr);
  final backgroundPolicy =
      MediaBackgroundPolicy.fromValue(node.mediaBackground(viewportPtr)) ??
      MediaBackgroundPolicy.unspecified;
  final pipPolicy =
      MediaPipPolicy.fromValue(node.mediaPip(viewportPtr)) ??
      MediaPipPolicy.unspecified;
  final sessionMetadata = readAetherMediaSessionMetadata(viewportPtr, node);
  final caps = readAetherMediaNodeCaps(
    viewportPtr,
    node,
    isTrusted: isTrusted,
    isVideo: isVideo,
  );
  return MediaConfig(
    nodeId: nodeId,
    src: src,
    poster: poster,
    autoPlay: autoPlay,
    muted: muted,
    loop: loop,
    objectFit: objectFit,
    controlsVisible: controlsVisible,
    playsInline: playsInline,
    preload: preload,
    playbackRate: playbackRate,
    remotePlayback: remotePlayback,
    backgroundPolicy: backgroundPolicy,
    pipPolicy: pipPolicy,
    sessionMetadata: sessionMetadata,
    caps: caps,
  );
}

/// Optional host-supplied native video/audio surface builder.
typedef MediaPlayerAdapter = Widget Function(
  BuildContext context,
  MediaConfig config,
  MediaController controller,
);

/// Optional host-supplied native camera preview builder for `CAMERA_VIEW`.
///
/// When the node has an `onBarcodeScanned` handler, [onBarcodeScanned] is
/// non-null: the preview calls it with each code's `(data, type)`, the same
/// data again only after a pause.
typedef CameraViewAdapter = Widget Function(
  BuildContext context, {
  required CameraFacing facing,
  required String semanticLabel,
  required List<Widget> overlayChildren,
  void Function(String data, String type)? onBarcodeScanned,
});

/// Controller driving a mounted `VIDEO` or `AUDIO` element's playback state,
/// `media.<id>.*` state store projection, and [MediaSessionArbiter].
final class MediaController extends ChangeNotifier {
  /// Creates a media controller for [config].
  MediaController({
    required this.runtimeController,
    required MediaConfig config,
    required this.onEvent,
  }) : _config = config {
    final sessionDur = config.sessionMetadata?.durationSeconds ?? 0.0;
    _durationSeconds = sessionDur > 0.0
        ? sessionDur
        : (config.caps.video ? 46.0 : 192.0);
    _muted = config.muted;
    _playbackRate = config.playbackRate;
    _playing = config.autoPlay;
  }

  /// Owning viewport runtime controller.
  final RuntimeController runtimeController;

  /// Callback invoked when media lifecycle events fire (`onPlay`, `onPause`,
  /// `onEnded`, `onTimeUpdate`, `onLoadedMetadata`, `onVolumeChange`).
  final void Function(String trigger, Map<String, Object?> payload) onEvent;

  MediaConfig _config;
  final Playback _playback = Playback();
  bool _playing = false;
  bool _muted = false;
  double _volume = 1.0;
  double _playbackRate = 1.0;
  double _currentTimeSeconds = 0.0;
  double _durationSeconds = 46.0;
  bool _inPip = false;
  bool _remoteActive = false;
  bool _fullscreen = false;
  int _lastLoops = 0;

  /// Current media configuration.
  MediaConfig get config => _config;

  /// Whether playback is currently active.
  bool get isPlaying => _playing;

  /// Whether audio output is muted.
  bool get isMuted => _muted;

  /// Audio volume in `[0.0, 1.0]`.
  double get volume => _volume;

  /// Playback speed multiplier in `[0.25, 4.0]`.
  double get playbackRate => _playbackRate;

  /// Current playback position in seconds.
  double get currentTimeSeconds => _currentTimeSeconds;

  /// Media duration in seconds.
  double get durationSeconds => _durationSeconds;

  /// Whether Picture-in-Picture is active for this node.
  bool get inPip => _inPip;

  /// Whether remote playback (AirPlay / Cast) is active for this node.
  bool get remoteActive => _remoteActive;

  /// Whether fullscreen presentation is active for this node.
  bool get isFullscreen => _fullscreen;

  String get _prefix => 'media.${_config.nodeId}.';

  /// Registers this node with the runtime's [MediaSessionArbiter] and
  /// seeds `media.<id>.*` state keys.
  void mount() {
    final arbiter = runtimeController.mediaSessionArbiter;
    final mountStep = arbiter.step(
      MediaSessionEvent.mount(id: _config.nodeId, caps: _config.caps),
    );
    _applyArbiterStep(mountStep);
    _syncStateStore();
    onEvent('onLoadedMetadata', <String, Object?>{
      'duration': _durationSeconds,
      'currentTime': _currentTimeSeconds,
    });
    if (_playing) {
      final playStep = arbiter.step(
        MediaSessionEvent.play(id: _config.nodeId, muted: _muted),
      );
      _applyArbiterStep(playStep);
      _syncStateStore();
      onEvent('onPlay', <String, Object?>{
        'currentTime': _currentTimeSeconds,
        'duration': _durationSeconds,
      });
    }
  }

  /// Updates configuration when the backing `UINode` rebuilds.
  void updateConfig(MediaConfig next) {
    final prev = _config;
    _config = next;
    final arbiter = runtimeController.mediaSessionArbiter;
    if (prev.nodeId != next.nodeId) {
      final unmountStep = arbiter.step(
        MediaSessionEvent.unmount(id: prev.nodeId, movedTo: next.nodeId),
      );
      _applyArbiterStep(unmountStep);
      final mountStep = arbiter.step(
        MediaSessionEvent.mount(id: next.nodeId, caps: next.caps),
      );
      _applyArbiterStep(mountStep);
      _syncStateStore();
    } else if (prev.caps.session != next.caps.session ||
        prev.caps.backgroundAudio != next.caps.backgroundAudio ||
        prev.caps.pip != next.caps.pip) {
      final step = arbiter.step(
        MediaSessionEvent.mount(id: next.nodeId, caps: next.caps),
      );
      _applyArbiterStep(step);
    }
    final nextDur = next.sessionMetadata?.durationSeconds ?? 0.0;
    if (nextDur > 0.0 && nextDur != _durationSeconds) {
      _durationSeconds = nextDur;
      _syncStateStore();
    }
    if (prev.playbackRate != next.playbackRate) {
      _playbackRate = next.playbackRate;
    }
    if (prev.muted != next.muted) {
      setMuted(next.muted);
    }
  }

  /// Unmounts this node from the runtime's [MediaSessionArbiter].
  void unmount({String? movedTo}) {
    final step = runtimeController.mediaSessionArbiter.step(
      MediaSessionEvent.unmount(id: _config.nodeId, movedTo: movedTo),
    );
    _applyArbiterStep(step);
  }

  /// Starts or resumes playback.
  void play() {
    if (_playing) {
      return;
    }
    if (_currentTimeSeconds >= _durationSeconds && _durationSeconds > 0.0) {
      _currentTimeSeconds = 0.0;
      _playback.advance(const PlaybackInputs());
    }
    _playing = true;
    final step = runtimeController.mediaSessionArbiter.step(
      MediaSessionEvent.play(id: _config.nodeId, muted: _muted),
    );
    _applyArbiterStep(step);
    _syncStateStore();
    onEvent('onPlay', <String, Object?>{
      'currentTime': _currentTimeSeconds,
      'duration': _durationSeconds,
    });
    notifyListeners();
  }

  /// Pauses playback.
  void pause() {
    if (!_playing) {
      return;
    }
    _playing = false;
    final step = runtimeController.mediaSessionArbiter.step(
      MediaSessionEvent.pause(id: _config.nodeId),
    );
    _applyArbiterStep(step);
    _syncStateStore();
    onEvent('onPause', <String, Object?>{
      'currentTime': _currentTimeSeconds,
      'duration': _durationSeconds,
    });
    notifyListeners();
  }

  /// Toggles between playing and paused.
  void togglePlay() {
    if (_playing) {
      pause();
    } else {
      play();
    }
  }

  /// Stops playback and resets position to `0.0`.
  void stop() {
    final wasPlaying = _playing;
    _playing = false;
    _currentTimeSeconds = 0.0;
    _playback.advance(const PlaybackInputs());
    final step = runtimeController.mediaSessionArbiter.step(
      MediaSessionEvent.pause(id: _config.nodeId),
    );
    _applyArbiterStep(step);
    _syncStateStore();
    if (wasPlaying) {
      onEvent('onPause', <String, Object?>{
        'currentTime': 0.0,
        'duration': _durationSeconds,
      });
    }
    notifyListeners();
  }

  /// Seeks to [seconds] (clamped to `[0, durationSeconds]`).
  void seekTo(double seconds) {
    if (!seconds.isFinite) {
      return;
    }
    final clamped = _durationSeconds > 0.0
        ? seconds.clamp(0.0, _durationSeconds)
        : math.max(0.0, seconds);
    _currentTimeSeconds = clamped;
    final norm = _durationSeconds > 0.0 ? (clamped / _durationSeconds) : 0.0;
    _playback.advance(
      PlaybackInputs(
        durationMs: _durationSeconds * 1000.0,
        progress: norm,
        speed: _playbackRate,
        state: _playing ? PlaybackState.playing : PlaybackState.paused,
        looping: _config.loop,
      ),
    );
    _syncStateStore();
    onEvent('onTimeUpdate', <String, Object?>{
      'currentTime': _currentTimeSeconds,
      'duration': _durationSeconds,
    });
    notifyListeners();
  }

  /// Sets mute state.
  void setMuted(bool nextMuted) {
    if (_muted == nextMuted) {
      return;
    }
    _muted = nextMuted;
    final step = runtimeController.mediaSessionArbiter.step(
      MediaSessionEvent.setMuted(id: _config.nodeId, muted: _muted),
    );
    _applyArbiterStep(step);
    _syncStateStore();
    onEvent('onVolumeChange', <String, Object?>{
      'muted': _muted,
      'volume': _volume,
    });
    notifyListeners();
  }

  /// Sets volume in `[0.0, 1.0]`.
  void setVolume(double nextVolume) {
    if (!nextVolume.isFinite) {
      return;
    }
    _volume = nextVolume.clamp(0.0, 1.0);
    _syncStateStore();
    onEvent('onVolumeChange', <String, Object?>{
      'muted': _muted,
      'volume': _volume,
    });
    notifyListeners();
  }

  /// Sets playback rate in `[0.25, 4.0]`.
  void setPlaybackRate(double nextRate) {
    if (!nextRate.isFinite || nextRate <= 0.0) {
      return;
    }
    _playbackRate = nextRate.clamp(0.25, 4.0);
    _syncStateStore();
    notifyListeners();
  }

  /// Enters or exits Picture-in-Picture if allowed by [MediaNodeCaps.pip].
  void setPip(bool active) {
    if (active && _config.caps.pip == PipMode.never) {
      return;
    }
    final step = runtimeController.mediaSessionArbiter.step(
      MediaSessionEvent.pipChanged(id: _config.nodeId, active: active),
    );
    _inPip = runtimeController.mediaSessionArbiter.inPip(_config.nodeId);
    _applyArbiterStep(step);
    _syncStateStore();
    notifyListeners();
  }

  /// Requests remote playback if `media_remote_playback` is enabled.
  void requestRemotePlayback() {
    if (!_config.remotePlayback) {
      return;
    }
    _remoteActive = true;
    _syncStateStore();
    notifyListeners();
  }

  /// Advances playback by one frame at monotonic clock [tMs].
  void tick(double tMs) {
    if (!_playing || _durationSeconds <= 0.0) {
      return;
    }
    final frame = _playback.advance(
      PlaybackInputs(
        tMs: tMs,
        durationMs: _durationSeconds * 1000.0,
        speed: _playbackRate,
        state: PlaybackState.playing,
        looping: _config.loop,
      ),
    );
    _currentTimeSeconds = frame.progress * _durationSeconds;
    if (frame.loops != _lastLoops) {
      _lastLoops = frame.loops;
    }
    if (frame.completed && !_config.loop) {
      _playing = false;
      runtimeController.mediaSessionArbiter.step(
        MediaSessionEvent.pause(id: _config.nodeId),
      );
      _syncStateStore();
      onEvent('onTimeUpdate', <String, Object?>{
        'currentTime': _currentTimeSeconds,
        'duration': _durationSeconds,
      });
      onEvent('onEnded', <String, Object?>{
        'currentTime': _currentTimeSeconds,
        'duration': _durationSeconds,
      });
      notifyListeners();
      return;
    }
    _syncStateStore();
    onEvent('onTimeUpdate', <String, Object?>{
      'currentTime': _currentTimeSeconds,
      'duration': _durationSeconds,
    });
    notifyListeners();
  }

  /// Synchronizes external writes to `media.<id>.*` from `MediaControlCommandPayload`.
  void onStateKeyChanged(String key, String? value) {
    if (!key.startsWith(_prefix)) {
      return;
    }
    final suffix = key.substring(_prefix.length);
    switch (suffix) {
      case 'playing':
        final wantPlay = value == 'true';
        if (wantPlay && !_playing) {
          play();
        } else if (!wantPlay && _playing) {
          pause();
        }
      case 'muted':
        final wantMute = value == 'true';
        if (wantMute != _muted) {
          setMuted(wantMute);
        }
      case 'volume':
        final v = double.tryParse(value ?? '');
        if (v != null && (v - _volume).abs() > 1e-4) {
          setVolume(v);
        }
      case 'playbackRate':
        final r = double.tryParse(value ?? '');
        if (r != null && (r - _playbackRate).abs() > 1e-4) {
          setPlaybackRate(r);
        }
      case 'seekTimeSeconds':
        final s = double.tryParse(value ?? '');
        if (s != null) {
          seekTo(s);
        }
      case 'pip':
        final wantPip = value == 'true';
        if (wantPip != _inPip) {
          setPip(wantPip);
        }
      case 'remote':
        if (value == 'true' && _config.remotePlayback && !_remoteActive) {
          requestRemotePlayback();
        } else if (value == 'false' && _remoteActive) {
          _remoteActive = false;
          _syncStateStore();
          notifyListeners();
        }
      case 'fullscreen':
        final wantFs = value == 'true';
        if (wantFs != _fullscreen) {
          _fullscreen = wantFs;
          notifyListeners();
        }
    }
  }

  void _applyArbiterStep(MediaSessionStep step) {
    if (runtimeController.isDisposed) {
      return;
    }
    final store = runtimeController.stateStore;
    if (step.owner != null) {
      store.setString('media.session.owner', step.owner!);
    } else {
      store.setString('media.session.owner', '');
    }
    for (final pauseId in step.pause) {
      if (pauseId == _config.nodeId) {
        _playing = false;
      }
      store.setString('media.$pauseId.playing', 'false');
    }
    if (step.enterPip != null) {
      if (step.enterPip == _config.nodeId) {
        _inPip = true;
      }
      store.setString('media.${step.enterPip}.pip', 'true');
    }
    if (step.exitPip != null) {
      if (step.exitPip == _config.nodeId) {
        _inPip = false;
      }
      store.setString('media.${step.exitPip}.pip', 'false');
    }
  }

  void _syncStateStore() {
    if (runtimeController.isDisposed ||
        runtimeController.stateStore.isDisposed) {
      return;
    }
    final store = runtimeController.stateStore;
    final tStr = _currentTimeSeconds.toStringAsFixed(1);
    final dStr = _durationSeconds.toStringAsFixed(1);
    store
      ..setString('${_prefix}playing', _playing ? 'true' : 'false')
      ..setString('${_prefix}muted', _muted ? 'true' : 'false')
      ..setString('${_prefix}volume', _volume.toStringAsFixed(2))
      ..setString('${_prefix}playbackRate', _playbackRate.toStringAsFixed(2))
      ..setString('${_prefix}time', tStr)
      ..setString('${_prefix}currentTime', tStr)
      ..setString('${_prefix}duration', dStr)
      ..setString('${_prefix}pip', _inPip ? 'true' : 'false')
      ..setString('${_prefix}remote', _remoteActive ? 'true' : 'false')
      ..setString('${_prefix}fullscreen', _fullscreen ? 'true' : 'false');
  }
}

String _formatMediaTimestamp(double seconds) {
  if (!seconds.isFinite || seconds < 0.0) {
    return '0:00';
  }
  final totalSecs = seconds.floor();
  final mins = totalSecs ~/ 60;
  final secs = totalSecs % 60;
  return '$mins:${secs.toString().padLeft(2, '0')}';
}

/// Interactive `VIDEO` widget supporting `media_src`, `media_poster`,
/// `media_auto_play`, `media_muted`, `media_loop`, `media_object_fit`,
/// `media_controls_visible`, `plays_inline`, `media_preload`,
/// `media_playback_rate`, `media_remote_playback`, `media_background`,
/// `media_pip`, and `media_session` metadata.
final class VideoView extends StatefulWidget {
  /// Creates a video view widget.
  const VideoView({
    required this.controller,
    required this.handle,
    required this.isDark,
    required this.posterBackdrop,
    required this.overlayChildren,
    required this.onMediaEvent,
    super.key,
  });

  /// Owning viewport runtime controller.
  final RuntimeController controller;

  /// UPB node handle of the `VIDEO` node.
  final int handle;

  /// Whether dark mode is active.
  final bool isDark;

  /// Pre-built poster backdrop widget.
  final Widget posterBackdrop;

  /// Child overlay widgets rendered inside the video stack.
  final List<Widget> overlayChildren;

  /// Callback firing `ClientAction` triggers (`onPlay`, `onPause`, `onEnded`,
  /// `onTimeUpdate`, `onLoadedMetadata`, `onVolumeChange`).
  final void Function(String trigger, Map<String, Object?> event) onMediaEvent;

  @override
  State<VideoView> createState() => _VideoViewState();
}

final class _VideoViewState extends State<VideoView>
    with SingleTickerProviderStateMixin, WidgetsBindingObserver {
  late MediaController _mediaController;
  Ticker? _ticker;

  MediaConfig _readConfig() {
    final vp = widget.controller.viewportPtr;
    final node = UpbNode(widget.handle);
    if (vp == 0 || !widget.controller.tree.isValid(node)) {
      return const MediaConfig(
        nodeId: 'invalid',
        src: '',
        poster: '',
        autoPlay: false,
        muted: false,
        loop: false,
        objectFit: BoxFit.contain,
        controlsVisible: true,
        playsInline: true,
        preload: MediaPreload.unspecified,
        playbackRate: 1.0,
        remotePlayback: false,
        backgroundPolicy: MediaBackgroundPolicy.unspecified,
        pipPolicy: MediaPipPolicy.unspecified,
        sessionMetadata: null,
        caps: MediaNodeCaps(),
      );
    }
    return resolveAetherMediaConfig(
      vp,
      node,
      isTrusted: widget.controller.stateStore.isRouteTrusted,
      isVideo: true,
    );
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    final cfg = _readConfig();
    _mediaController = MediaController(
      runtimeController: widget.controller,
      config: cfg,
      onEvent: (trig, payload) {
        if (mounted) {
          widget.onMediaEvent(trig, payload);
        }
      },
    )..addListener(_onMediaChanged);
    _mediaController.mount();
    widget.controller.stateStore.addKeyListener(_onStateKey);
    _syncTicker();
  }

  @override
  void didUpdateWidget(covariant VideoView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.controller, widget.controller)) {
      oldWidget.controller.stateStore.removeKeyListener(_onStateKey);
      widget.controller.stateStore.addKeyListener(_onStateKey);
    }
    _mediaController.updateConfig(_readConfig());
    _syncTicker();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    final arbiter = widget.controller.mediaSessionArbiter;
    if (state == AppLifecycleState.paused ||
        state == AppLifecycleState.hidden) {
      final step = arbiter.step(const MediaSessionEvent.background());
      _mediaController._applyArbiterStep(step);
      _syncTicker();
    } else if (state == AppLifecycleState.resumed) {
      final step = arbiter.step(const MediaSessionEvent.foreground());
      _mediaController._applyArbiterStep(step);
      _syncTicker();
    }
  }

  void _onStateKey(String key, String? value) {
    if (!mounted) {
      return;
    }
    _mediaController.onStateKeyChanged(key, value);
  }

  void _onMediaChanged() {
    if (!mounted) {
      return;
    }
    _syncTicker();
    setState(() {});
  }

  void _syncTicker() {
    if (_mediaController.isPlaying) {
      _ticker ??= createTicker((elapsed) {
        _mediaController.tick(elapsed.inMicroseconds / 1000.0);
      });
      if (!_ticker!.isActive) {
        _ticker!.start();
      }
    } else {
      _ticker?.stop();
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _ticker?.dispose();
    if (!widget.controller.stateStore.isDisposed) {
      widget.controller.stateStore.removeKeyListener(_onStateKey);
    }
    _mediaController
      ..removeListener(_onMediaChanged)
      ..unmount()
      ..dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final cfg = _mediaController.config;
    final adapter = widget.controller.mediaPlayerAdapter;
    if (adapter != null) {
      return adapter(context, cfg, _mediaController);
    }
    final progress = _mediaController.durationSeconds > 0.0
        ? (_mediaController.currentTimeSeconds /
                  _mediaController.durationSeconds)
              .clamp(0.0, 1.0)
        : 0.32;
    final displayFactor =
        (_mediaController.currentTimeSeconds == 0.0 &&
            !_mediaController.isPlaying)
        ? 0.32
        : progress;
    final timeLabel =
        '${_formatMediaTimestamp(_mediaController.currentTimeSeconds)} / '
        '${_formatMediaTimestamp(_mediaController.durationSeconds)}';
    final accentColor =
        resolveAetherTokenColor('color-accent', dark: widget.isDark) ??
        const Color(0xFF38BDF8);

    return Stack(
      fit: StackFit.expand,
      children: <Widget>[
        FittedBox(
          fit: cfg.objectFit,
          clipBehavior: Clip.hardEdge,
          child: SizedBox(
            width: 320,
            height: 180,
            child: widget.posterBackdrop,
          ),
        ),
        if (cfg.sessionMetadata != null &&
            cfg.sessionMetadata!.title.isNotEmpty)
          Positioned(
            top: 8,
            left: 10,
            right: 10,
            child: IgnorePointer(
              child: Text(
                cfg.sessionMetadata!.artist.isNotEmpty
                    ? '${cfg.sessionMetadata!.title} — ${cfg.sessionMetadata!.artist}'
                    : cfg.sessionMetadata!.title,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(
                  fontFamily: 'AetherRoboto',
                  fontFamilyFallback: aetherDefaultFontFallback,
                  fontSize: 11,
                  fontWeight: FontWeight.w600,
                  color: Color(0xFFE2E8F0),
                ),
              ),
            ),
          ),
        Center(
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: _mediaController.togglePlay,
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: const Color(0xB30F172A),
                shape: BoxShape.circle,
                border: Border.all(color: const Color(0xCCFFFFFF), width: 2),
              ),
              child: SizedBox(
                width: 48,
                height: 48,
                child: Center(
                  child: CustomPaint(
                    size: const Size(18, 18),
                    painter: _MediaTransportGlyphPainter(
                      isPlaying: _mediaController.isPlaying,
                      color: const Color(0xFFFFFFFF),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
        if (cfg.controlsVisible)
          Align(
            alignment: Alignment.bottomCenter,
            child: ColoredBox(
              color: const Color(0xB3020617),
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: 12,
                  vertical: 8,
                ),
                child: Row(
                  children: <Widget>[
                    GestureDetector(
                      behavior: HitTestBehavior.opaque,
                      onTap: _mediaController.togglePlay,
                      child: CustomPaint(
                        size: const Size(12, 12),
                        painter: _MediaTransportGlyphPainter(
                          isPlaying: _mediaController.isPlaying,
                          color: const Color(0xFFFFFFFF),
                        ),
                      ),
                    ),
                    const SizedBox(width: 8),
                    Text(
                      timeLabel,
                      style: const TextStyle(
                        fontFamily: 'AetherRoboto',
                        fontFamilyFallback: aetherDefaultFontFallback,
                        fontSize: 11,
                        color: Color(0xFFE2E8F0),
                      ),
                    ),
                    const SizedBox(width: 10),
                    Expanded(
                      child: SizedBox(
                        height: 4,
                        child: DecoratedBox(
                          decoration: const BoxDecoration(
                            color: Color(0x55FFFFFF),
                            borderRadius: BorderRadius.all(Radius.circular(2)),
                          ),
                          child: Align(
                            alignment: Alignment.centerLeft,
                            child: FractionallySizedBox(
                              widthFactor: displayFactor,
                              heightFactor: 1.0,
                              child: DecoratedBox(
                                decoration: BoxDecoration(
                                  color: accentColor,
                                  borderRadius: const BorderRadius.all(
                                    Radius.circular(2),
                                  ),
                                ),
                              ),
                            ),
                          ),
                        ),
                      ),
                    ),
                    if (cfg.caps.pip != PipMode.never) ...<Widget>[
                      const SizedBox(width: 8),
                      GestureDetector(
                        behavior: HitTestBehavior.opaque,
                        onTap: () =>
                            _mediaController.setPip(!_mediaController.inPip),
                        child: const Text(
                          'PiP',
                          style: TextStyle(
                            fontFamily: 'AetherRoboto',
                            fontFamilyFallback: aetherDefaultFontFallback,
                            fontSize: 10,
                            fontWeight: FontWeight.w600,
                            color: Color(0xFFE2E8F0),
                          ),
                        ),
                      ),
                    ],
                    if (cfg.remotePlayback) ...<Widget>[
                      const SizedBox(width: 8),
                      GestureDetector(
                        behavior: HitTestBehavior.opaque,
                        onTap: _mediaController.requestRemotePlayback,
                        child: const Text(
                          'Cast',
                          style: TextStyle(
                            fontFamily: 'AetherRoboto',
                            fontFamilyFallback: aetherDefaultFontFallback,
                            fontSize: 10,
                            fontWeight: FontWeight.w600,
                            color: Color(0xFFE2E8F0),
                          ),
                        ),
                      ),
                    ],
                  ],
                ),
              ),
            ),
          ),
        ...widget.overlayChildren,
      ],
    );
  }
}

/// Interactive `AUDIO` widget supporting `media_src`, `media_auto_play`,
/// `media_muted`, `media_loop`, `media_controls_visible`, `media_preload`,
/// `media_playback_rate`, `media_remote_playback`, `media_background`, and
/// `media_session` metadata.
final class AudioView extends StatefulWidget {
  /// Creates an audio player widget.
  const AudioView({
    required this.controller,
    required this.handle,
    required this.isDark,
    required this.onMediaEvent,
    super.key,
  });

  /// Owning viewport runtime controller.
  final RuntimeController controller;

  /// UPB node handle of the `AUDIO` node.
  final int handle;

  /// Whether dark mode is active.
  final bool isDark;

  /// Callback firing `ClientAction` triggers (`onPlay`, `onPause`, `onEnded`,
  /// `onTimeUpdate`, `onLoadedMetadata`, `onVolumeChange`).
  final void Function(String trigger, Map<String, Object?> event) onMediaEvent;

  @override
  State<AudioView> createState() => _AudioViewState();
}

final class _AudioViewState extends State<AudioView>
    with SingleTickerProviderStateMixin, WidgetsBindingObserver {
  late MediaController _mediaController;
  Ticker? _ticker;

  MediaConfig _readConfig() {
    final vp = widget.controller.viewportPtr;
    final node = UpbNode(widget.handle);
    if (vp == 0 || !widget.controller.tree.isValid(node)) {
      return const MediaConfig(
        nodeId: 'invalid',
        src: '',
        poster: '',
        autoPlay: false,
        muted: false,
        loop: false,
        objectFit: BoxFit.contain,
        controlsVisible: true,
        playsInline: true,
        preload: MediaPreload.unspecified,
        playbackRate: 1.0,
        remotePlayback: false,
        backgroundPolicy: MediaBackgroundPolicy.unspecified,
        pipPolicy: MediaPipPolicy.unspecified,
        sessionMetadata: null,
        caps: MediaNodeCaps(video: false),
      );
    }
    return resolveAetherMediaConfig(
      vp,
      node,
      isTrusted: widget.controller.stateStore.isRouteTrusted,
      isVideo: false,
    );
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    final cfg = _readConfig();
    _mediaController = MediaController(
      runtimeController: widget.controller,
      config: cfg,
      onEvent: (trig, payload) {
        if (mounted) {
          widget.onMediaEvent(trig, payload);
        }
      },
    )..addListener(_onMediaChanged);
    _mediaController.mount();
    widget.controller.stateStore.addKeyListener(_onStateKey);
    _syncTicker();
  }

  @override
  void didUpdateWidget(covariant AudioView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.controller, widget.controller)) {
      oldWidget.controller.stateStore.removeKeyListener(_onStateKey);
      widget.controller.stateStore.addKeyListener(_onStateKey);
    }
    _mediaController.updateConfig(_readConfig());
    _syncTicker();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    final arbiter = widget.controller.mediaSessionArbiter;
    if (state == AppLifecycleState.paused ||
        state == AppLifecycleState.hidden) {
      final step = arbiter.step(const MediaSessionEvent.background());
      _mediaController._applyArbiterStep(step);
      _syncTicker();
    } else if (state == AppLifecycleState.resumed) {
      final step = arbiter.step(const MediaSessionEvent.foreground());
      _mediaController._applyArbiterStep(step);
      _syncTicker();
    }
  }

  void _onStateKey(String key, String? value) {
    if (!mounted) {
      return;
    }
    _mediaController.onStateKeyChanged(key, value);
  }

  void _onMediaChanged() {
    if (!mounted) {
      return;
    }
    _syncTicker();
    setState(() {});
  }

  void _syncTicker() {
    if (_mediaController.isPlaying) {
      _ticker ??= createTicker((elapsed) {
        _mediaController.tick(elapsed.inMicroseconds / 1000.0);
      });
      if (!_ticker!.isActive) {
        _ticker!.start();
      }
    } else {
      _ticker?.stop();
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _ticker?.dispose();
    if (!widget.controller.stateStore.isDisposed) {
      widget.controller.stateStore.removeKeyListener(_onStateKey);
    }
    _mediaController
      ..removeListener(_onMediaChanged)
      ..unmount()
      ..dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final cfg = _mediaController.config;
    final adapter = widget.controller.mediaPlayerAdapter;
    if (adapter != null) {
      return adapter(context, cfg, _mediaController);
    }
    if (!cfg.controlsVisible) {
      return const SizedBox.shrink();
    }
    final surfaceBg = widget.isDark
        ? const Color(0xFF1E293B)
        : const Color(0xFFF1F5F9);
    final borderColor = widget.isDark
        ? const Color(0xFF334155)
        : const Color(0xFFCBD5E1);
    final primaryColor =
        resolveAetherTokenColor('color-primary', dark: widget.isDark) ??
        const Color(0xFF2563EB);
    final textColor = widget.isDark
        ? const Color(0xFFF8FAFC)
        : const Color(0xFF0F172A);
    final trackBg = widget.isDark
        ? const Color(0xFF334155)
        : const Color(0xFFCBD5E1);
    final progress = _mediaController.durationSeconds > 0.0
        ? (_mediaController.currentTimeSeconds /
                  _mediaController.durationSeconds)
              .clamp(0.0, 1.0)
        : 0.25;
    final displayFactor =
        (_mediaController.currentTimeSeconds == 0.0 &&
            !_mediaController.isPlaying)
        ? 0.25
        : progress;
    final timeLabel =
        '${_formatMediaTimestamp(_mediaController.currentTimeSeconds)} / '
        '${_formatMediaTimestamp(_mediaController.durationSeconds)}';

    return SizedBox(
      height: 44,
      width: double.infinity,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: surfaceBg,
          border: Border.all(color: borderColor),
          borderRadius: const BorderRadius.all(Radius.circular(22)),
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12),
          child: Row(
            children: <Widget>[
              GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: _mediaController.togglePlay,
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: primaryColor,
                    shape: BoxShape.circle,
                  ),
                  child: SizedBox(
                    width: 28,
                    height: 28,
                    child: Center(
                      child: CustomPaint(
                        size: const Size(10, 10),
                        painter: _MediaTransportGlyphPainter(
                          isPlaying: _mediaController.isPlaying,
                          color: const Color(0xFFFFFFFF),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
              const SizedBox(width: 10),
              Text(
                timeLabel,
                style: TextStyle(
                  fontFamily: 'AetherRoboto',
                  fontFamilyFallback: aetherDefaultFontFallback,
                  fontSize: 12,
                  fontWeight: FontWeight.w500,
                  color: textColor,
                ),
              ),
              const SizedBox(width: 10),
              Expanded(
                child: SizedBox(
                  height: 4,
                  child: DecoratedBox(
                    decoration: BoxDecoration(
                      color: trackBg,
                      borderRadius: const BorderRadius.all(Radius.circular(2)),
                    ),
                    child: Align(
                      alignment: Alignment.centerLeft,
                      child: FractionallySizedBox(
                        widthFactor: displayFactor,
                        heightFactor: 1.0,
                        child: DecoratedBox(
                          decoration: BoxDecoration(
                            color: primaryColor,
                            borderRadius: const BorderRadius.all(
                              Radius.circular(2),
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// `CAMERA_VIEW` widget honoring `camera_facing`, `a11y_label`, and an optional
/// host [CameraViewAdapter].
final class CameraView extends StatelessWidget {
  /// Creates a camera viewfinder widget.
  const CameraView({
    required this.controller,
    required this.facing,
    required this.semanticLabel,
    required this.width,
    required this.height,
    required this.overlayChildren,
    this.onBarcodeScanned,
    super.key,
  });

  /// Owning viewport runtime controller.
  final RuntimeController controller;

  /// Runs the node's `onBarcodeScanned` handler; `null` when it has none.
  final void Function(String data, String type)? onBarcodeScanned;

  /// Requested camera lens direction (`front` or `back`).
  final CameraFacing facing;

  /// Resolved accessibility label for the viewfinder.
  final String semanticLabel;

  /// Viewfinder width in logical pixels.
  final double width;

  /// Viewfinder height in logical pixels.
  final double height;

  /// Overlay widgets stacked above the camera preview.
  final List<Widget> overlayChildren;

  @override
  Widget build(BuildContext context) {
    final adapter = controller.cameraViewAdapter;
    if (adapter != null) {
      return SizedBox(
        width: width,
        height: height,
        child: adapter(
          context,
          facing: facing,
          semanticLabel: semanticLabel,
          overlayChildren: overlayChildren,
          onBarcodeScanned: onBarcodeScanned,
        ),
      );
    }
    return SizedBox(
      width: width,
      height: height,
      child: Stack(
        fit: StackFit.expand,
        children: <Widget>[
          Semantics(
            label: semanticLabel,
            container: true,
            child: const ColoredBox(color: Color(0xFF000000)),
          ),
          ...overlayChildren,
        ],
      ),
    );
  }
}

final class _MediaTransportGlyphPainter extends CustomPainter {
  const _MediaTransportGlyphPainter({
    required this.isPlaying,
    required this.color,
  });

  final bool isPlaying;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()
      ..color = color
      ..style = PaintingStyle.fill;
    if (isPlaying) {
      final barW = size.width * 0.28;
      canvas.drawRect(Rect.fromLTWH(0, 0, barW, size.height), paint);
      canvas.drawRect(
        Rect.fromLTWH(size.width - barW, 0, barW, size.height),
        paint,
      );
      return;
    }
    final path = Path()
      ..moveTo(0, 0)
      ..lineTo(size.width, size.height * 0.5)
      ..lineTo(0, size.height)
      ..close();
    canvas.drawPath(path, paint);
  }

  @override
  bool shouldRepaint(covariant _MediaTransportGlyphPainter oldDelegate) =>
      oldDelegate.isPlaying != isPlaying || oldDelegate.color != color;
}

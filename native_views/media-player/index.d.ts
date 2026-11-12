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

import * as React from 'react';

/** External subtitle or caption track configuration for `MediaPlayer`. */
export interface MediaSubtitleTrack {
  /** WebVTT or TTML subtitle track URL */
  src: string;
  /** BCP-47 language code (e.g. 'en', 'es') */
  srclang?: string;
  /** Human-readable track label */
  label?: string;
  kind?: 'subtitles' | 'captions' | 'descriptions' | 'chapters';
  isDefault?: boolean;
}

/** Props accepted by the `@aether/media-player` `MediaPlayer` component. */
export interface MediaPlayerProps {
  id?: string;
  /** Media or manifest URL (.mpd, .m3u8, .mp4, .webm) */
  src?: string;
  manifestType?: 'auto' | 'dash' | 'hls' | 'progressive';
  /** Poster image shown before playback starts */
  poster?: string;
  autoPlay?: boolean;
  muted?: boolean;
  loop?: boolean;
  controls?: boolean;
  playsInline?: boolean;
  /** Playback speed multiplier (0.25..4.0) */
  playbackRate?: number;
  /** Initial playback position in seconds */
  startPosition?: number;
  objectFit?: 'contain' | 'cover' | 'fill';
  /** Intrinsic width/height ratio (e.g. 1.7778 for 16:9) */
  aspectRatio?: number;
  subtitles?: MediaSubtitleTrack[];
  /** BCP-47 language tag of active subtitle track (empty string disables captions) */
  selectedSubtitleLang?: string;
  /** BCP-47 language tag of preferred audio track */
  selectedAudioLang?: string;
  /** Optional ABR bitrate cap in bits per second */
  maxBitrateBps?: number;
  pipEnabled?: boolean;
  /** Picture-in-picture (`media.pip`): `"auto"` also enters it when the user leaves the app. */
  pip?: 'none' | 'manual' | 'auto';
  /** Publishes lock-screen / notification metadata and lets this node own the media session. */
  mediaSession?: {
    title?: string;
    artist?: string;
    album?: string;
    artwork?: string;
    duration?: number;
  };
  /** `"audio"` keeps the session owner playing in the background (`media.background_audio`). */
  background?: 'none' | 'audio';
  /** Allows remote playback routes (`media.remote_playback`). */
  remotePlayback?: boolean;
  disableRemotePlayback?: boolean;
  /** Optional Widevine / FairPlay DRM license server URL */
  drmLicenseUrl?: string;
  drmScheme?: 'none' | 'widevine' | 'fairplay' | 'clearkey';
  onLoadedMetadata?: (event: {
    duration: number;
    width: number;
    height: number;
  }) => void;
  onTimeUpdate?: (event: {
    currentTime: number;
    duration: number;
    buffered: number;
    playbackRate: number;
  }) => void;
  onPlay?: (event: {currentTime: number}) => void;
  onPause?: (event: {currentTime: number}) => void;
  onEnded?: (event: {currentTime: number; duration: number}) => void;
  onWaiting?: (event: {currentTime: number}) => void;
  onPlaying?: (event: {currentTime: number}) => void;
  onRateChange?: (event: {playbackRate: number}) => void;
  onQualityChange?: (event: {
    width: number;
    height: number;
    bitrate: number;
  }) => void;
  onTrackChange?: (event: {subtitleLang: string; audioLang: string}) => void;
  onFullscreenChange?: (event: {fullscreen: boolean}) => void;
  onPipChange?: (event: {pip: boolean}) => void;
  onRemotePlaybackChange?: (event: {
    remote: boolean;
    deviceName: string;
  }) => void;
  onNextTrack?: () => void;
  onPreviousTrack?: () => void;
  onError?: (event: {code: string; message: string}) => void;
  width?: string | number;
  height?: string | number;
  style?: React.CSSProperties;
  fallback?: React.ReactNode;
  children?: React.ReactNode;
}

/**
 * Advanced adaptive streaming media player backed by ExoPlayer (Media3) on
 * Android, AVFoundation on iOS, and Shaka Player on Web.
 */
export declare const MediaPlayer: React.FC<MediaPlayerProps>;
// tslint:disable-next-line:no-default-export
export default MediaPlayer;

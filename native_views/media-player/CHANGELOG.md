# Changelog — `@aether/media-player`

## Unreleased

*   Native view contract 3: `"contract": "^3"`. The per-instance fallback is the
    `fallback={…}` prop (the web template's `${fallback}`); the view takes no
    children.

## 1.0.0

*   Initial release of `@aether/media-player` (`<MediaPlayer>` /
    `MediaPlayer(...)`) for Android (`androidx.media3` ExoPlayer), iOS
    (`AVFoundation` / `AVPlayerLayer` / `AVPictureInPictureController`), and Web
    (`Shaka Player` with native `<video>` fallback).
*   Support for adaptive streaming manifests (`DASH` `.mpd`, `HLS` `.m3u8`, and
    progressive `.mp4`/`.webm`), external subtitle tracks (`subtitles`),
    language selection (`selectedSubtitleLang`, `selectedAudioLang`), ABR
    bitrate caps (`maxBitrateBps`), `playbackRate`, `startPosition`,
    Picture-in-Picture (`pipEnabled`), and `useVideo(id)` controller commands.

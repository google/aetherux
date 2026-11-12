# Changelog — `@aether/media-player`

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

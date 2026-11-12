# Changelog — `@aether/lottie`

## 1.0.0

*   Initial release of `@aether/lottie` (`<Lottie>` / `Lottie(...)`) for Android
    (`lottie-compose`), iOS (`Swift Lottie`), and Web (`lottie-web` light SVG
    build).
*   Unified playback driven by Aether's `Playback` model (`STATE_SEMANTICS.md`
    §16) supporting `progress`, `playbackSpeed`, `progressStart`, `progressEnd`,
    `playbackState`, `loop`, and `onAnimationComplete` / `onLoad` /
    `onLoadError` events.
*   Support for inline `src` JSON, remote `.json` and `.lottie` (`dotLottie`)
    `url`s, bundled `resource`s, `valueOverrides` (`LottieValueOverride`),
    `contentMode`, `flipForRtl`, and fallback children / poster.

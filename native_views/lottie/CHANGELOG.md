# Changelog — `@aether/lottie`

## Unreleased

*   Native view contract 3: `"contract": "^3"`. The per-instance fallback is the
    `fallback={…}` prop (the web template's `${fallback}`); the view takes no
    children.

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

<!--
  Copyright 2026 Google LLC

  Licensed under the Apache License, Version 2.0 (the "License");
  you may not use this file except in compliance with the License.
  You may obtain a copy of the License at

      http://www.apache.org/licenses/LICENSE-2.0

  Unless required by applicable law or agreed to in writing, software
  distributed under the License is distributed on an "AS IS" BASIS,
  WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
  See the License for the specific language governing permissions and
  limitations under the License.
-->

# `@aether/lottie`

Lottie animations drawn by each platform's Lottie player at the position
Aether's playback model computes (STATE_SEMANTICS.md §16), so playback, speed
changes, ranges, looping, scrubbing and completion events behave the same on
Android, iOS and the web, and the same as Aether's SVG animations.

| Platform | Player                                                       |
| :------- | :----------------------------------------------------------- |
| Android  | lottie-compose                                               |
| iOS      | Swift Lottie                                                 |
| Web      | lottie-web light, SVG renderer only and no expression engine |
:          : (staged from `third_party/javascript/lottie` or              :
:          : `node_modules/lottie-web`)                                   :

## Use

```json
"native_views": {"@aether/lottie": "^1.0"}
```

```jsx
<Lottie url="https://example.com/heart.json" playbackState={playing ? "playing" : "paused"}
        loop onAnimationComplete={() => setState("loops", loops + 1)}>
  <Image src="/heart_poster.png" />   {/* poster: shown until the first frame and on error */}
</Lottie>
```

Props, events and their types are in
[`aether_native_view.json`](aether_native_view.json). The children are the
poster and the fallback: they render while the animation loads, if it fails to
load, on untrusted routes where a `url` isn't `https`, and on clients that
didn't link the package.

## Security

*   Payloads over 4 MiB are not parsed.
*   On untrusted routes only `https` URLs are fetched.
*   Lottie expressions never run (lottie-web light has no expression engine, and
    the native players are not given any).

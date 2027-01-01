<!--
  Copyright 2026 Google LLC
  SPDX-License-Identifier: Apache-2.0
-->

# M0 Phone Benchmark (Pixel 8a & iPhone 15)

> **BENCHMARK-ONLY.** This directory lives in `.bazelignore` and is excluded from
> `//native_views:packages`. QuickJS (`rquickjs`) is compiled here solely to
> measure the M0 engine choice on real phones and is **never** shipped in any
> production AetherUX or Three-Live package.

## What it measures

1. **Realistic game tick + thread crossing** (`busy_game.js` + `game_runtime.js` + `three-live-sim-core`):
   - 100 scripted drones + 20 trigger pads + 20 balls (20 events/tick) + HUD state updates.
   - Runs on a dedicated 8 MiB worker thread (or serial `.userInteractive` `DispatchQueue` for JSC).
   - Reports end-to-end frame latency (`p50`, `p95`, `p99`, `p99.9`, `max`, `mean`, frames `> 4 ms`), first-minute vs last-minute drift (for 10-minute runs), pure thread-crossing no-op (`Math.abs(1.0)`), bytes per frame, and final simulation state hash (to confirm cross-engine determinism).
   - **M0 target:** `p99 <= 4.0 ms` over a 10-minute continuous paced 60 Hz run.
   - **Engines:**
     - **Android:** Boa 0.21, QuickJS 0.9 (`rquickjs`)
     - **iOS:** Boa 0.21, QuickJS 0.9 (`rquickjs`), JavaScriptCore (JSC, system framework; note `JscGameHost.swift` uses Swift array bridging rather than zero-copy `JSTypedArrayGetBytesPtr`, so its numbers are a slight upper bound on JSC bridge cost)
2. **RealityKit fixed scene (iOS only):**
   - 200 moving prefab clones (4 shared meshes/materials), 1 shadowed directional light, 500 pooled moving particle quads.
   - **M0 target:** steady 60 fps on iPhone 15.

## Pixel 8a (Android 14+, `arm64-v8a`)

Prerequisites: Rust (`rustup`), Android NDK (under `~/Android/Sdk/ndk/` or `ANDROID_NDK_HOME`), `adb`, and a `three-live` checkout with `simulation/core` (pass `THREE_LIVE_DIR` if it is not at `~/three-live`).

### Option A — Fastest: standalone binary via `adb shell`

```bash
cd native_views/game/bench/phone
THREE_LIVE_DIR=~/three-live ./build.sh android

adb push dist/android/game_phone_bench /data/local/tmp/game_phone_bench
adb shell chmod +x /data/local/tmp/game_phone_bench

# Quick 10-second sanity check (both engines, confirms hash match):
adb shell /data/local/tmp/game_phone_bench both 10

# Full 10-minute paced 60 Hz M0 run (saves JSON report):
adb shell /data/local/tmp/game_phone_bench both 600 --paced --json > pixel8a_600s.json
```

### Option B — Android app screen (with keep-screen-on & Copy JSON)

```bash
cd native_views/game/bench/phone
THREE_LIVE_DIR=~/three-live ./build.sh android

cd android
# Uses the repo root Gradle wrapper (requires JDK 17–21; set JAVA_HOME if your default JDK is newer):
../../../../../gradlew -p . assembleRelease
adb install -r app/build/outputs/apk/release/app-release.apk
adb shell am start -n com.google.aetherux.gamebench/.MainActivity

# Optional: stream JSON report to your terminal:
adb logcat -s GamePhoneBench
```

In the app, select **10 min**, leave **Paced 60 Hz** checked, tap **Both**, and tap **Copy JSON Report** when finished.

## iPhone 15 (iOS 17–26, `arm64`)

Prerequisites (on macOS): Xcode 16+, Rust (`rustup`), optional `xcodegen` (`brew install xcodegen`), and a `three-live` checkout with `simulation/core`.

```bash
cd native_views/game/bench/phone
THREE_LIVE_DIR=~/three-live ./build.sh ios

cd ios
xcodegen generate
open GamePhoneBench.xcodeproj
```

(If you don't have `xcodegen`, create a new iOS App in Xcode, add `ios/Sources/*.swift`, `ios/Resources/*.js`, and `ios/Libs/libgame_phone_bench.a`, set Objective-C Bridging Header to `Sources/BridgingHeader.h`, and add `JavaScriptCore` and `RealityKit` frameworks.)

In Xcode:
1. Select your **Team** under *Signing & Capabilities* and change the Bundle Identifier if needed.
2. Select your connected **iPhone 15** and switch the Run scheme build configuration to **Release** (*Product → Scheme → Edit Scheme → Run → Build Configuration → Release*) — **do not benchmark Debug builds**.
3. Run (**⌘R**):
   - **Script Engines tab:** pick **10 min**, enable **Paced 60 Hz**, tap **All 3** (Boa, QuickJS, JSC), then tap **Copy JSON Report**.
   - **RealityKit tab:** pick **60s** (or **10m**), leave **Shadow** and **500 Particles** on, tap **Start**, then tap **Copy JSON**.
   - Both JSON reports are also printed to the Xcode console between `*_JSON_BEGIN` / `*_JSON_END`.

## Host smoke test (do NOT treat as phone numbers)

```bash
cd native_views/game/bench/phone
THREE_LIVE_DIR=~/three-live ./build.sh host
./rust/target/release/game_phone_bench both 5
```

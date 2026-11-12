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

// settings.gradle.kts
pluginManagement {
  repositories {
    google()
    mavenCentral()
    gradlePluginPortal()
  }
}

dependencyResolutionManagement {
  repositoriesMode.set(RepositoriesMode.PREFER_SETTINGS)
  repositories {
    google()
    mavenCentral()
  }
}

rootProject.name = "aether_ux"

include(":client_android_sdk")

if (file("client/android/compose/sdk").exists()) {
  project(":client_android_sdk").projectDir = file("client/android/compose/sdk")
} else if (file("client/android").exists()) {
  project(":client_android_sdk").projectDir = file("client/android")
}

val outRoot = System.getenv("AETHER_OUT_ROOT") ?: "bazel-bin"

include(":app")

// `bin/aether build --platform=android` sets AETHER_ANDROID_APP_DIR to the harness it prebuilt for
// the app being built; without it, the in-tree demo app's harness.
project(":app").projectDir =
  file(System.getenv("AETHER_ANDROID_APP_DIR") ?: "$outRoot/apps/aetherux/android/app")

val threeLiveMobileRoot =
  sequenceOf(
      providers.gradleProperty("threeLiveAndroidDir").orNull,
      System.getenv("THREE_LIVE_ANDROID_DIR"),
      "native_views/three-live/vendor/mobile",
      "../three_live/mobile",
    )
    .filterNotNull()
    .map { file(it) }
    .firstOrNull { it.resolve("android/build.gradle.kts").exists() }

if (threeLiveMobileRoot != null) {
  include(":mobile:android")
  project(":mobile:android").projectDir = threeLiveMobileRoot.resolve("android")
  if (threeLiveMobileRoot.resolve("android-filament/build.gradle.kts").exists()) {
    include(":mobile:android-filament")
    project(":mobile:android-filament").projectDir = threeLiveMobileRoot.resolve("android-filament")
  }
  gradle.allprojects {
    configurations.all {
      resolutionStrategy.dependencySubstitution {
        substitute(module("com.google.threelive:compiler")).using(project(":mobile:android"))
        if (threeLiveMobileRoot.resolve("android-filament/build.gradle.kts").exists()) {
          substitute(module("com.google.threelive:filament"))
            .using(project(":mobile:android-filament"))
        }
      }
    }
  }
}

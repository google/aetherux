#!/usr/bin/env bash
# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

# Creates the example app in example/app from React Native's template and
# installs the package into it from a tarball (`npm pack`), so the app sees
# exactly what npm users get. Then applies the settings the Aether SDK needs.
#
# Usage: example/setup.sh path/to/aetherux-react-native-x.y.z.tgz

set -euo pipefail

RN_VERSION="0.81.6"
CLI_VERSION="20.0.0"

here="$(cd "$(dirname "$0")" && pwd)"
tarball="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
app="$here/app"

rm -rf "$app"
cd "$here"
npx --yes "@react-native-community/cli@$CLI_VERSION" init AetherExample \
  --version "$RN_VERSION" \
  --directory app \
  --skip-git-init \
  --install-pods false \
  --pm npm

cd "$app"
npm install --save "$tarball"
cp "$here/App.tsx" App.tsx

# In-place edits that work with both GNU and BSD sed.
edit() {
  local expr="$1" file="$2"
  sed -i.orig -e "$expr" "$file" && rm -f "$file.orig"
}

# Android: the SDK's minimum is API 26, and it's built with core library
# desugaring, which the app then needs too. Enable R8 shrinking in release
# builds so unused AndroidX, Compose, and React Native classes are stripped.
edit 's/minSdkVersion = [0-9][0-9]*/minSdkVersion = 26/' android/build.gradle
edit 's/def enableProguardInReleaseBuilds = false/def enableProguardInReleaseBuilds = true/' android/app/build.gradle
cat >> android/build.gradle <<'EOF'

// Where the Aether Android SDK comes from: the local Maven repository that
// scripts/stage_native_sdk.py publishes to.
allprojects {
  repositories {
    mavenLocal()
  }
}
EOF
cat >> android/app/build.gradle <<'EOF'

// The Aether Android SDK uses Java library desugaring.
android {
  compileOptions {
    coreLibraryDesugaringEnabled true
  }
}
dependencies {
  coreLibraryDesugaring "com.android.tools:desugar_jdk_libs:2.1.5"
}
EOF
# The core library is built for arm64-v8a.
edit 's/^reactNativeArchitectures=.*/reactNativeArchitectures=arm64-v8a/' android/gradle.properties

# iOS: the SDK's minimum is iOS 16.
edit "s/^platform :ios, .*/platform :ios, '16.0'/" ios/Podfile

echo "Created $app"

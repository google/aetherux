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

import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
  id("com.android.application")
  id("org.jetbrains.kotlin.android")
  id("org.jetbrains.kotlin.plugin.compose")
}

android {
  namespace = "com.google.aetherux.app"
  compileSdk = 35

  defaultConfig {
    applicationId = "dev.aetherux.app"
    minSdk = 26
    targetSdk = 35
    versionCode = 1
    versionName = "1.2.0"
    manifestPlaceholders["MAPS_API_KEY"] =
      (project.findProperty("GOOGLE_MAPS_API_KEY") as? String)?.takeIf { it.isNotBlank() }
        ?: (project.findProperty("MAPS_API_KEY") as? String)?.takeIf { it.isNotBlank() }
        ?: System.getenv("GOOGLE_MAPS_API_KEY")?.takeIf { it.isNotBlank() }
        ?: System.getenv("MAPS_API_KEY")?.takeIf { it.isNotBlank() }
        ?: "AETHER_DEV_MAPS_API_KEY"
  }

  signingConfigs {
    val rawKeystorePath =
      (project.findProperty("AETHER_KEYSTORE_FILE") as? String)?.takeIf { it.isNotBlank() }
        ?: System.getenv("AETHER_KEYSTORE_FILE")?.takeIf { it.isNotBlank() }
    val resolvedKeystore = rawKeystorePath?.let { raw ->
      val expanded =
        if (raw.startsWith("~/")) System.getProperty("user.home") + raw.removePrefix("~") else raw
      listOf(file(expanded), rootProject.file(expanded)).firstOrNull { it.exists() }
    }
    if (resolvedKeystore != null) {
      create("release") {
        storeFile = resolvedKeystore
        storePassword =
          (project.findProperty("AETHER_KEYSTORE_PASSWORD") as? String)
            ?: System.getenv("AETHER_KEYSTORE_PASSWORD")
        keyAlias =
          (project.findProperty("AETHER_KEY_ALIAS") as? String) ?: System.getenv("AETHER_KEY_ALIAS")
        keyPassword =
          (project.findProperty("AETHER_KEY_PASSWORD") as? String)
            ?: System.getenv("AETHER_KEY_PASSWORD")
            ?: storePassword
      }
    }
  }

  buildTypes {
    release {
      isMinifyEnabled = false
      proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
      signingConfigs.findByName("release")?.let { signingConfig = it }
    }
  }

  buildFeatures {
    compose = true
    buildConfig = true
  }

  compileOptions {
    isCoreLibraryDesugaringEnabled = true
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
  }

  packaging {
    jniLibs {
      useLegacyPackaging = false
      pickFirsts += "**/*.so"
    }
  }

  sourceSets { getByName("main") { assets.srcDirs("src/main/assets") } }

  // AAPT's default pattern drops every asset directory starting with `_`, which would leave out
  // `_aether/` (the route bundle and scripts): the app would ship with no installed routes. This
  // is the default without `<dir>_*`.
  androidResources {
    ignoreAssetsPattern = "!.svn:!.git:!.ds_store:!*.scc:.*:!CVS:!thumbs.db:!picasa.ini:!*~"
  }
}

kotlin { compilerOptions { jvmTarget.set(JvmTarget.JVM_17) } }

dependencies {
  coreLibraryDesugaring("com.android.tools:desugar_jdk_libs:2.1.5")
  implementation(project(":client_android_sdk"))

  implementation("androidx.core:core-ktx:1.12.0")
  implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.7.0")
  implementation("androidx.activity:activity-compose:1.8.2")
  implementation("androidx.compose.ui:ui:1.7.8")
  implementation("androidx.compose.ui:ui-graphics:1.7.8")
  implementation("androidx.compose.foundation:foundation:1.7.8")
  implementation("androidx.compose.material:material:1.7.8")
  implementation("androidx.compose.material3:material3:1.3.2")

  // Layout fetch client. The SSE live stream comes from the SDK's SseClient.
  implementation("com.squareup.okhttp3:okhttp:4.12.0")
}

// The app's native view packages' Maven dependencies (e.g. `@aether/maps` adds
// play-services-maps), written by the scaffolder from aether.lock.json.
if (file("native_views.gradle.kts").exists()) {
  apply(from = "native_views.gradle.kts")
}

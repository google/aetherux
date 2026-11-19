/*
 * Copyright 2026 Google LLC
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

// `com.github.google.chart-live:mermaid-live-compose`: `MermaidLive` and `ChartSceneCanvas`.
plugins {
  id("com.android.library")
  id("org.jetbrains.kotlin.android")
  id("org.jetbrains.kotlin.plugin.compose")
  `maven-publish`
}

android {
  namespace = "com.google.chartlive.compose"
  compileSdk = 35
  defaultConfig { minSdk = 24 }
  buildFeatures { compose = true }
  compileOptions {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
  }
  kotlinOptions { jvmTarget = "17" }
  sourceSets { getByName("main") { java.srcDirs("src/main/kotlin") } }
  publishing { singleVariant("release") { withSourcesJar() } }
}

dependencies {
  api(project(":mermaid-live-android"))
  implementation(platform("androidx.compose:compose-bom:2024.12.01"))
  implementation("androidx.compose.foundation:foundation")
  implementation("androidx.compose.ui:ui")
  implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
}

publishing {
  publications {
    register<MavenPublication>("release") {
      groupId = "com.github.google.chart-live"
      artifactId = "mermaid-live-compose"
      version = "0.1.0"
      afterEvaluate { from(components["release"]) }
    }
  }
}

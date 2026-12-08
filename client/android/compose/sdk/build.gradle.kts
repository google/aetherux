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
import org.jetbrains.kotlin.gradle.dsl.KotlinVersion

plugins {
  kotlin("android")
  kotlin("plugin.compose")
  id("com.android.library")
  `maven-publish`
}

android {
  namespace = "com.google.aetherux.render"
  compileSdk = 35

  defaultConfig {
    minSdk = 26
    consumerProguardFiles("../proguard-rules.pro")
    aarMetadata { minCompileSdk = 26 }
  }

  buildFeatures { compose = true }

  compileOptions {
    isCoreLibraryDesugaringEnabled = true
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
  }

  sourceSets {
    getByName("main") {
      // `scanner/` is the system camera module (AetherScannerModule.kt): Gradle builds only, since it
      // needs Play services. The SDK loads it by name.
      java.srcDirs("src", "src/main/java", "scanner")
      jniLibs.srcDirs("libs")
      // The SDK's ART baseline profile lives at AGP's default location, src/main/baseline-prof.txt
      // (also used by Bazel, see BUILD `baseline_profiles`). AGP packages it into the AAR and
      // merges it into every consuming app's assets/dexopt/baseline.prof. Regenerate it with
      // ../device_benchmark/make_baseline_profile.py (see its header).
    }
  }

  publishing {
    singleVariant("release") {
      withSourcesJar()
      withJavadocJar()
    }
  }
}

kotlin {
  compilerOptions {
    jvmTarget.set(JvmTarget.JVM_17)
    // The published library targets Kotlin 2.2 (language, API and the stdlib it depends on), so
    // apps compiling with Kotlin 2.1 or later can use it: a compiler reads the metadata of the
    // next Kotlin version.
    languageVersion.set(KotlinVersion.KOTLIN_2_2)
    apiVersion.set(KotlinVersion.KOTLIN_2_2)
  }
  coreLibrariesVersion = "2.2.21"
}

val generateNodeAccessors by
  tasks.registering(Exec::class) {
    val repoRoot = projectDir.resolve("../../../../").canonicalFile
    val protoFile = repoRoot.resolve("protocol/layout.proto")
    val scriptFile = repoRoot.resolve("tools/gen_node_accessors.py")
    val ktBridgeOut = projectDir.resolve("src/com/google/aetherux/render/UpbNodeBridge.kt")
    val ktNodeOut = projectDir.resolve("src/com/google/aetherux/render/UpbNode.kt")
    val rustOut = layout.buildDirectory.file("generated/aether/jni_node_accessors.rs")
    val rustCOut = layout.buildDirectory.file("generated/aether/c_node_accessors.rs")
    val swiftBridgeOut = layout.buildDirectory.file("generated/aether/UpbNodeBridge.swift")
    val swiftNodeOut = layout.buildDirectory.file("generated/aether/UpbNode.swift")

    inputs.files(
      protoFile,
      scriptFile,
      repoRoot.resolve("core/src/c_node_tree.rs"),
      repoRoot.resolve("core/src/c_fast_text_and_scene.rs"),
      repoRoot.resolve("core/src/entity_arena.rs"),
      repoRoot.resolve("client/ios/swiftui/sdk/UpbTree.swift"),
      repoRoot.resolve("client/ios/swiftui/sdk/UpbTreeControls.swift"),
    )
    outputs.files(ktBridgeOut, ktNodeOut)

    doFirst { layout.buildDirectory.dir("generated/aether").get().asFile.mkdirs() }

    commandLine(
      "python3",
      scriptFile.absolutePath,
      "--proto",
      protoFile.absolutePath,
      "--rust_out",
      rustOut.get().asFile.absolutePath,
      "--rust_c_out",
      rustCOut.get().asFile.absolutePath,
      "--kotlin_bridge_out",
      ktBridgeOut.absolutePath,
      "--kotlin_node_out",
      ktNodeOut.absolutePath,
      "--swift_bridge_out",
      swiftBridgeOut.get().asFile.absolutePath,
      "--swift_node_out",
      swiftNodeOut.get().asFile.absolutePath,
      "--handwritten_rust",
      repoRoot.resolve("core/src/c_node_tree.rs").absolutePath,
      "--handwritten_rust",
      repoRoot.resolve("core/src/c_fast_text_and_scene.rs").absolutePath,
      "--handwritten_rust",
      repoRoot.resolve("core/src/entity_arena.rs").absolutePath,
      "--handwritten_swift",
      repoRoot.resolve("client/ios/swiftui/sdk/UpbTree.swift").absolutePath,
      "--swift_enum_mirrors",
      repoRoot.resolve("client/ios/swiftui/sdk/UpbTreeControls.swift").absolutePath,
    )
  }

tasks.named("preBuild") { dependsOn(generateNodeAccessors) }

dependencies {
  coreLibraryDesugaring("com.android.tools:desugar_jdk_libs:2.1.5")
  implementation("androidx.appcompat:appcompat:1.8.0")
  implementation("androidx.core:core-ktx:1.12.0")
  implementation("androidx.compose.ui:ui:1.7.8")
  implementation("androidx.activity:activity-compose:1.8.2")
  implementation("androidx.compose.animation:animation:1.7.8")
  implementation("androidx.compose.foundation:foundation:1.7.8")
  implementation("androidx.compose.material3:material3:1.3.2")

  // Lifecycle & SavedState
  implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.6.2")
  implementation("androidx.lifecycle:lifecycle-viewmodel-ktx:2.6.2")
  implementation("androidx.savedstate:savedstate-ktx:1.2.1")

  // The flat canvas list host (AetherPerfFlags.flatCanvasLists, FlatCanvasHost.kt), and
  // ExploreByTouchHelper for the virtual a11y tree of its flat items.
  implementation("androidx.recyclerview:recyclerview:1.4.0")
  implementation("androidx.customview:customview:1.2.0")

  // WebViewCompat.startUpWebView, for MediaPrewarm.
  implementation("androidx.webkit:webkit:1.11.0")

  // Installs the app's baseline profile (ours + AndroidX's) on installs that don't come from Play
  // (sideload, other stores); Play delivers it at install time as dex metadata instead.
  // Compose UI already pulls it in transitively; named so the dependency is intentional.
  implementation("androidx.profileinstaller:profileinstaller:1.4.1")

  // The system camera module (scanner/): Google's code scanner for one-shot QR scans. Its UI lives
  // in Play services, so it adds almost nothing to the app. CameraX and ML Kit come with the
  // optional viewfinder module (../viewfinder/), which the scaffolder stages only where needed.
  implementation("com.google.android.gms:play-services-code-scanner:16.1.0")
}

afterEvaluate {
  publishing {
    publications {
      create<MavenPublication>("release") {
        from(components["release"])
        groupId = "com.google.aetherux"
        artifactId = "aether-compose"
        version = "1.2.0"

        pom {
          name.set("Aether Compose")
          description.set(
            "AetherUX Declarative Native & Server-Driven UI Engine for Jetpack Compose"
          )
          url.set("https://aetherux.dev")
          licenses {
            license {
              name.set("Apache-2.0")
              url.set("https://www.apache.org/licenses/LICENSE-2.0.txt")
            }
          }
          developers {
            developer {
              id.set("aetherux")
              name.set("AetherUX Core Team")
            }
          }
        }
      }
    }
  }
}

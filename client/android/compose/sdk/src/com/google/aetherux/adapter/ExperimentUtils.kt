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

@file:Suppress("PackageName")

package com.google.aetherux.adapter

import com.google.aetherux.render.StateStore

/**
 * Public helper for syncing A/B testing experiment flags into Kotlin StateStore and emitting
 * experiment exposure telemetry events.
 */
object ExperimentUtils {
  /**
   * Syncs active study flags into stateStore under 'sys.experiments' and dispatches exposure
   * telemetry.
   */
  fun syncExperiments(
    stateStore: StateStore,
    studyId: String,
    arm: String,
    flags: Map<String, Any>,
  ) {
    for ((flagName, flagValue) in flags) {
      stateStore.setState("sys.experiments.$flagName", flagValue.toString())
    }
    stateStore.setState("sys.experiments._active_study", studyId)
    stateStore.setState("sys.experiments._active_arm", arm)

    Telemetry.logExperimentExposure(studyId, arm)
  }

  /**
   * Syncs a snapshot of on-device experiment flags (e.g. from Phenotype/Heterodyne) into
   * [stateStore] under `sys.experiments.<flag>` and logs exposure telemetry for each entry in
   * [exposures] (`studyId` to `arm`).
   */
  fun syncExperimentFlags(
    stateStore: StateStore,
    flags: Map<String, Any>,
    exposures: Map<String, String> = emptyMap(),
  ) {
    for ((flagName, flagValue) in flags) {
      stateStore.setState("sys.experiments.$flagName", flagValue.toString())
    }
    if (exposures.isNotEmpty()) {
      val sortedPairs =
        exposures.entries.sortedBy { it.key }.joinToString(",") { "${it.key}:${it.value}" }
      stateStore.setState("sys.experiments._active_studies", sortedPairs)
      for ((studyId, arm) in exposures) {
        Telemetry.logExperimentExposure(studyId, arm)
      }
    }
  }

  /** Removes a previously synced on-device experiment flag (`sys.experiments.<flagName>`). */
  fun removeExperimentFlag(stateStore: StateStore, flagName: String) {
    stateStore.removeState("sys.experiments.$flagName")
  }

  /** Resolves a suffixed route path for an experiment variation arm. */
  fun resolveExperimentRoute(baseRoute: String, studyId: String?, arm: String?): String {
    return com.google.aetherux.render.DirectJniBridge.nativeResolveExperimentRoute(
      baseRoute,
      studyId,
      arm,
    )
  }
}

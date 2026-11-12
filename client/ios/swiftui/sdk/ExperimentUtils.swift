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

import Foundation
import aether_client_core_shared

/// Public helper for syncing A/B testing experiment flags into Swift StateStore
/// and emitting experiment exposure telemetry events.
public struct ExperimentUtils {
  /**
   * Syncs active study flags into stateStore under 'sys.experiments' and dispatches exposure telemetry.
   */
  public static func syncExperiments(
    stateStore: StateStore,
    studyId: String,
    arm: String,
    flags: [String: Any]
  ) {
    for (flagName, flagValue) in flags {
      stateStore.setState(key: "sys.experiments.\(flagName)", value: "\(flagValue)")
    }
    stateStore.setState(key: "sys.experiments._active_study", value: studyId)
    stateStore.setState(key: "sys.experiments._active_arm", value: arm)

    Telemetry.shared.logExperimentExposure(studyId: studyId, arm: arm)
  }

  /**
   * Syncs a snapshot of on-device experiment flags (e.g. from Phenotype/Heterodyne) into
   * `stateStore` under `sys.experiments.<flag>` and logs exposure telemetry for each entry in
   * `exposures` (`studyId` to `arm`).
   */
  public static func syncExperimentFlags(
    stateStore: StateStore,
    flags: [String: Any],
    exposures: [String: String] = [:]
  ) {
    for (flagName, flagValue) in flags {
      stateStore.setState(key: "sys.experiments.\(flagName)", value: "\(flagValue)")
    }
    if !exposures.isEmpty {
      let sortedPairs =
        exposures
        .sorted { $0.key < $1.key }
        .map { "\($0.key):\($0.value)" }
        .joined(separator: ",")
      stateStore.setState(key: "sys.experiments._active_studies", value: sortedPairs)
      for (studyId, arm) in exposures {
        Telemetry.shared.logExperimentExposure(studyId: studyId, arm: arm)
      }
    }
  }

  /** Removes a previously synced on-device experiment flag (`sys.experiments.<flagName>`). */
  public static func removeExperimentFlag(stateStore: StateStore, flagName: String) {
    stateStore.removeState(key: "sys.experiments.\(flagName)")
  }

  /**
   * Resolves a suffixed route path for an experiment variation arm.
   */
  public static func resolveExperimentRoute(baseRoute: String, studyId: String?, arm: String?)
    -> String
  {
    return aetherResolveExperimentRoute(baseRoute: baseRoute, studyId: studyId, arm: arm)
  }
}

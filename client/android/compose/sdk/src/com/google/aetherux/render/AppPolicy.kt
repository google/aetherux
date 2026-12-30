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

package com.google.aetherux.render

/**
 * The app's policy for routes from origins it does not own: `app_kind` and
 * `sandbox.external_routes` in `aether_app_config.json`, as the bundler stamped them into the
 * bundle the app ships ([fromBundle]). Never read from a server response: it decides how far other
 * servers are believed in the first place.
 *
 * Every default is closed ([CLOSED]): an ordinary app opens no foreign origin in-app, and a URL
 * from one goes to the system browser.
 */
class AppPolicy(
  /** A developer host (`"app_kind": "dev_host"`): an app that exists to open other apps. */
  val devHost: Boolean,
  /** Allowed origins' own servers decide their routes' trust, each in a session of its own. */
  val perOriginTrust: Boolean,
  /** `sandbox.external_routes.allow`: the origins the app may open in-app. */
  val externalAllow: List<String>,
  /**
   * `sandbox.allow_loopback_http`: allow plain `http://` script fetches to strict loopback hosts
   * (`127.0.0.1`, `localhost`, `::1`) on trusted, non-MCP-guest routes. Default false.
   */
  val allowLoopbackHttp: Boolean = false,
) {
  /** How the app may open a URL from an origin it does not own. */
  enum class ExternalAccess {
    /** Not in-app: the system browser opens it. */
    REFUSE,
    /** In-app, untrusted. */
    UNTRUSTED,
    /** In-app, in a session of its own, trusted as its own server says ([sessionOrigin]). */
    PER_ORIGIN,
  }

  /** How the app may open [url]. Anything but an http(s) URL with a host is refused. */
  fun accessFor(url: String): ExternalAccess =
    when (LayoutCache.externalAccess(devHost, perOriginTrust, externalAllow.toTypedArray(), url)) {
      1 -> ExternalAccess.UNTRUSTED
      2 -> ExternalAccess.PER_ORIGIN
      else -> ExternalAccess.REFUSE
    }

  /**
   * Whether a developer host may show [url]'s origin only once its server answers as an `aether
   * dev` server (`X-Aether-Token`): every origin but loopback and those `allow` names exactly. A
   * developer host opens apps under development, not deployed ones. Always false for an ordinary
   * app.
   */
  fun requiresDevServer(url: String): Boolean =
    LayoutCache.requiresDevServer(devHost, externalAllow.toTypedArray(), url)

  companion object {
    /** An ordinary app that opens no foreign origin in-app. */
    @JvmField val CLOSED = AppPolicy(devHost = false, perOriginTrust = false, emptyList())

    /** The policy stamped into [bundleBytes], a bundle the app ships; [CLOSED] without one. */
    @JvmStatic
    fun fromBundle(bundleBytes: ByteArray): AppPolicy {
      val flat = LayoutCache.appPolicyOf(bundleBytes) ?: return CLOSED
      if (flat.size < 3) return CLOSED
      return AppPolicy(
        devHost = flat[0] == "1",
        perOriginTrust = flat[1] == "1",
        externalAllow = flat.drop(3).filterNotNull(),
        allowLoopbackHttp = flat[2] == "1",
      )
    }
  }
}

/**
 * Asks the user whether the app from [origin] may use a sensitive capability ([CAPABILITY_CAMERA],
 * [CAPABILITY_CLIPBOARD_READ], [CAPABILITY_LOCATION]), for apps a developer host opened in a
 * session of their own ([AetherHostState.sessionOrigin]). The host shows the prompt, may remember
 * the answer per origin, and calls [onResult] exactly once, on any thread.
 */
fun interface CapabilityConsent {
  fun request(origin: String, capability: String, onResult: (Boolean) -> Unit)

  companion object {
    const val CAPABILITY_CAMERA = "camera"
    const val CAPABILITY_CLIPBOARD_READ = "clipboard_read"
    const val CAPABILITY_LOCATION = "location"
  }
}

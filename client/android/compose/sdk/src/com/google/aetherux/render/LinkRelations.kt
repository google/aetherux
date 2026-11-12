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

import android.content.Intent
import android.net.Uri

/**
 * The HTML `rel` tokens of a link (`link_relations`, space-separated) that change how following it
 * opens:
 * - `external`: the link leaves the app for the system browser, as `target="_blank"` does, when it
 *   is an absolute http(s) URL;
 * - `noopener`, and `noreferrer` (which implies `noopener`): a link that leaves the app opens in a
 *   browsing context of its own, a separate task rather than one stacked on the app's. Neither
 *   platform sends a `Referer` with a link it hands to the system, so `noreferrer` needs nothing
 *   more.
 *
 * Mirrors iOS `LinkRelations` (FlatNodeActions.swift), where an app opened through
 * `UIApplication.open` always runs in its own context.
 */
internal object LinkRelations {
  /** The lowercase tokens of [rel]. */
  fun tokens(rel: String): Set<String> =
    rel
      .split(' ', '\t', '\n', '\u000C', '\r')
      .filter { it.isNotEmpty() }
      .mapTo(HashSet()) { it.lowercase() }

  /** Whether a link with [rel] to [url] leaves the app (`external` on an absolute http(s) URL). */
  fun opensExternally(rel: String, url: String): Boolean {
    val scheme = url.trim().substringBefore("://", missingDelimiterValue = "").lowercase()
    return (scheme == "http" || scheme == "https") && "external" in tokens(rel)
  }

  /** Whether a link with [rel] that leaves the app opens in a context of its own. */
  fun opensInSeparateContext(rel: String): Boolean {
    val t = tokens(rel)
    return "noopener" in t || "noreferrer" in t
  }

  /** The flags of the `ACTION_VIEW` intent that opens a link with [rel] outside the app. */
  fun externalIntentFlags(rel: String): Int {
    var flags = Intent.FLAG_ACTIVITY_NEW_TASK
    if (opensInSeparateContext(rel)) {
      flags = flags or Intent.FLAG_ACTIVITY_NEW_DOCUMENT or Intent.FLAG_ACTIVITY_MULTIPLE_TASK
    }
    return flags
  }

  /** [nav] as a link with [rel] follows it: an `external` link opens outside the app. */
  fun applying(rel: String, nav: TypedLinkNavigation): TypedLinkNavigation =
    if (!nav.opensExternally && opensExternally(rel, nav.url)) {
      nav.copy(targetContext = TargetContext.TARGET_CONTEXT_NEW)
    } else {
      nav
    }

  /** The intent that opens [url], a link with [rel], outside the app. */
  fun externalViewIntent(url: String, rel: String): Intent =
    Intent(Intent.ACTION_VIEW, Uri.parse(url.trim())).apply { flags = externalIntentFlags(rel) }

  /**
   * Opens [url], a link with [rel], outside the app; the system's chooser decides which app. A
   * missing handler is logged, as [openInSystemBrowser] does.
   */
  fun openExternally(context: android.content.Context?, url: String, rel: String) {
    if (context == null) return
    try {
      context.startActivity(externalViewIntent(url, rel))
    } catch (e: Exception) {
      Log.w("No app can open the URL: ${e.message}")
    }
  }
}

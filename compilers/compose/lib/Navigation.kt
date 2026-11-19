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

// Aether arguments on stock Navigation Compose: an embedded router's URL history mode and each
// destination's document title. A plain `NavHost(navController, startDestination) {
// composable(route)
// { ... } }` is stock and resolves to Navigation Compose; these overloads only apply when the
// Aether-only argument is passed, so they never compete with the stock ones.

@file:Suppress("UNUSED_PARAMETER")

package com.google.aetherux

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.navigation.NavBackStackEntry
import androidx.navigation.NavController
import androidx.navigation.NavGraphBuilder
import androidx.navigation.NavHostController

/**
 * A stock `NavHost` whose destinations are also URLs: `historyMode` is `"browser"` (the path is the
 * URL), `"hash"` (`#/path`) or `"memory"` (no URL), and `title` is the document title while no
 * destination sets its own.
 */
@Composable
fun NavHost(
  navController: NavHostController,
  startDestination: String,
  historyMode: String,
  modifier: Modifier = Modifier,
  title: String = "",
  builder: NavGraphBuilder.() -> Unit,
) {}

/** A stock `composable` destination with the document `title` shown while it is current. */
fun NavGraphBuilder.composable(
  route: String,
  title: String,
  modifier: Modifier = Modifier,
  content: @Composable (NavBackStackEntry) -> Unit,
) {}

/** Navigates to `route`; `replace = true` replaces the current entry (no new back-stack entry). */
fun NavController.navigate(route: String, replace: Boolean) {}

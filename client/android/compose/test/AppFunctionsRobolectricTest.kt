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

@file:Suppress("PackageName", "GlobalCoroutineDispatchers")

package com.google.aetherux

import android.content.Context
import androidx.appfunctions.AppFunctionData
import androidx.appfunctions.AppFunctionInvalidArgumentException
import androidx.appfunctions.AppFunctionName
import androidx.appfunctions.AppFunctionSearchSpec
import androidx.appfunctions.ExecuteAppFunctionRequest
import androidx.appfunctions.ExecuteAppFunctionResponse
import androidx.appfunctions.testing.AppFunctionTestRule
import androidx.test.core.app.ApplicationProvider
import com.google.aetherux.generated.AetherAppFunctionAvailability
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.AgentToolSession
import com.google.aetherux.render.AgentTools
import com.google.aetherux.render.ClientAction
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.applySerializedLayout
import com.google.common.truth.Truth.assertThat
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * End-to-end Robolectric verification of KSP-compiled `AetherAppFunctions.kt` and
 * [AetherAppFunctionAvailability] against AndroidX AppFunctions (`AppFunctionTestRule`).
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [36], qualifiers = "w360dp-h640dp-xxhdpi")
class AppFunctionsRobolectricTest : AetherHostTestBase() {

  private val context: Context = ApplicationProvider.getApplicationContext()

  @get:Rule(order = 2) val appFunctionTestRule = AppFunctionTestRule(context)

  private fun ident(name: String) =
    com.google.api.expr.v1alpha1.Expr.newBuilder()
      .setIdentExpr(com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName(name))
      .build()

  private fun searchFlightsTool(guarded: Boolean = false) =
    com.google.aetherux.protocol.AgentToolDeclaration.newBuilder()
      .setName("search_flights")
      .setDescription("Search available flights for an origin city.")
      .setExecutionScope(
        com.google.aetherux.protocol.AgentToolExecutionScope
          .AGENT_TOOL_EXECUTION_SCOPE_FOREGROUND_UI
      )
      .addParameters(
        com.google.aetherux.protocol.AgentToolParam.newBuilder()
          .setName("origin")
          .setType(com.google.aetherux.protocol.AgentToolParamType.AGENT_TOOL_PARAM_TYPE_STRING)
          .setRequired(true)
          .setBoundStateKey("origin")
      )
      .addParameters(
        com.google.aetherux.protocol.AgentToolParam.newBuilder()
          .setName("passengers")
          .setType(com.google.aetherux.protocol.AgentToolParamType.AGENT_TOOL_PARAM_TYPE_INTEGER)
          .setBoundStateKey("passengers")
      )
      .addParameters(
        com.google.aetherux.protocol.AgentToolParam.newBuilder()
          .setName("tags")
          .setType(
            com.google.aetherux.protocol.AgentToolParamType.AGENT_TOOL_PARAM_TYPE_STRING_ARRAY
          )
          .setBoundStateKey("tags")
      )
      .addParameters(
        com.google.aetherux.protocol.AgentToolParam.newBuilder()
          .setName("filters")
          .setType(com.google.aetherux.protocol.AgentToolParamType.AGENT_TOOL_PARAM_TYPE_OBJECT)
          .setBoundStateKey("filters")
      )
      .setOnExecute(protoAction("onExecute", setStateCmd("searched", "yes")))
      .setResultExpr(ident("origin"))
      .apply { if (guarded) setAvailabilityGuard(ident("loggedIn")) }
      .build()

  private class Attached(
    val viewportState: AetherHostState,
    val store: StateStore,
    val dispatched: MutableList<Pair<ClientAction, String>>,
    val session: AgentToolSession,
  ) : AutoCloseable {
    override fun close() {
      AgentTools.detach(session)
      viewportState.close()
    }
  }

  private fun mountSearchScreen(guarded: Boolean = false): Attached {
    val viewportState = trustedViewportState()
    val store = StateStore()
    val screen =
      com.google.aetherux.protocol.UIScreen.newBuilder()
        .setScreenId("app_functions_screen_$guarded")
        .setRoot(uiNode("root", nt("BOX")))
        .addAgentTools(searchFlightsTool(guarded = guarded))
        .build()
    applySerializedLayout(TestLinker.linked(screen), viewportState, store)
    val dispatched = mutableListOf<Pair<ClientAction, String>>()
    val session = AgentToolSession(viewportState, store, { a, k -> dispatched += a to k }, {})
    AgentTools.attach(session)
    return Attached(viewportState, store, dispatched, session)
  }

  @Test(timeout = 15_000)
  fun kspIndexesGeneratedServiceAndExecutesToolRoundTrip() = runBlocking {
    val manager = appFunctionTestRule.getAppFunctionManager()
    val searchId = AetherAppFunctionAvailability.functionIds.getValue("search_flights")
    val clearId = "com.google.aetherux.generated.AetherAppFunctions#clear_results"

    val initialStates =
      manager
        .getAppFunctionStates(
          listOf(
            AppFunctionName(context.packageName, searchId),
            AppFunctionName(context.packageName, clearId),
          )
        )
        .associate { it.functionName.functionIdentifier to it.isEnabled }
    // Foreground tools start disabled; background tools start enabled.
    assertThat(initialStates[searchId]).isFalse()
    assertThat(initialStates[clearId]).isTrue()

    val metadata =
      manager
        .searchAppFunctions(
          AppFunctionSearchSpec(
            functionNames = setOf(AppFunctionName(context.packageName, searchId))
          )
        )
        .single()

    mountSearchScreen().use { attached ->
      val response =
        manager.executeAppFunction(
          ExecuteAppFunctionRequest(
            targetPackageName = context.packageName,
            functionIdentifier = metadata.id,
            functionParameters =
              AppFunctionData.Builder(metadata.parameters, metadata.packageMetadata.components)
                .setString("origin", "SFO")
                .setLong("passengers", 2L)
                .setStringList("tags", listOf("nonstop", "morning"))
                .setString("filters", """{"cabin":"eco"}""")
                .build(),
          )
        )
      assertThat(response).isInstanceOf(ExecuteAppFunctionResponse.Success::class.java)
      val success = response as ExecuteAppFunctionResponse.Success
      assertThat(
          success.returnValue.getString(ExecuteAppFunctionResponse.Success.PROPERTY_RETURN_VALUE)
        )
        .isEqualTo("SFO")
      assertThat(attached.store.getState("origin")).isEqualTo("SFO")
      assertThat(attached.store.getState("passengers")).isEqualTo("2")
      assertThat(attached.store.getState("tags")).isEqualTo("""["nonstop","morning"]""")
      assertThat(attached.store.getState("filters")).isEqualTo("""{"cabin":"eco"}""")
      assertThat(attached.dispatched.single().second).isEqualTo("agent:search_flights:0")

      // Malformed JSON for an `object` parameter maps to AppFunctionInvalidArgumentException.
      val badJson =
        manager.executeAppFunction(
          ExecuteAppFunctionRequest(
            targetPackageName = context.packageName,
            functionIdentifier = metadata.id,
            functionParameters =
              AppFunctionData.Builder(metadata.parameters, metadata.packageMetadata.components)
                .setString("origin", "SFO")
                .setString("filters", "not-json")
                .build(),
          )
        )
      assertThat(badJson).isInstanceOf(ExecuteAppFunctionResponse.Error::class.java)
      assertThat((badJson as ExecuteAppFunctionResponse.Error).error)
        .isInstanceOf(AppFunctionInvalidArgumentException::class.java)
    }

    // With no screen attached, invoking returns AppFunctionInvalidArgumentException.
    val detachedResponse =
      manager.executeAppFunction(
        ExecuteAppFunctionRequest(
          targetPackageName = context.packageName,
          functionIdentifier = metadata.id,
          functionParameters =
            AppFunctionData.Builder(metadata.parameters, metadata.packageMetadata.components)
              .setString("origin", "LAX")
              .build(),
        )
      )
    assertThat(detachedResponse).isInstanceOf(ExecuteAppFunctionResponse.Error::class.java)
    val err = (detachedResponse as ExecuteAppFunctionResponse.Error).error
    assertThat(err).isInstanceOf(AppFunctionInvalidArgumentException::class.java)
    assertThat(err.message).contains("No screen with agent tools is showing")
  }

  @Test(timeout = 15_000)
  fun availabilitySyncTogglesForegroundStateWithGuardAndScreenLifecycle() = runBlocking {
    val manager = appFunctionTestRule.getAppFunctionManager()
    val searchId = AetherAppFunctionAvailability.functionIds.getValue("search_flights")
    val searchName = AppFunctionName(context.packageName, searchId)

    suspend fun isSearchEnabled(): Boolean =
      manager.getAppFunctionStates(listOf(searchName)).single().isEnabled

    AetherAppFunctionAvailability.install(context, manager, Dispatchers.Unconfined).use {
      assertThat(isSearchEnabled()).isFalse()

      mountSearchScreen(guarded = true).use { attached ->
        // Guard (`loggedIn`) starts false -> remains disabled.
        assertThat(isSearchEnabled()).isFalse()

        attached.store.setState("loggedIn", "true")
        attached.session.refresh()
        assertThat(isSearchEnabled()).isTrue()

        attached.store.setState("loggedIn", "false")
        attached.session.refresh()
        assertThat(isSearchEnabled()).isFalse()

        attached.store.setState("loggedIn", "true")
        attached.session.refresh()
        assertThat(isSearchEnabled()).isTrue()
      }

      // Detaching the screen disables the foreground AppFunction again.
      assertThat(isSearchEnabled()).isFalse()
    }
  }
}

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

import com.google.aetherux.render.AgentTool
import com.google.aetherux.render.AgentToolCodec
import com.google.aetherux.render.AgentToolException
import com.google.aetherux.render.AgentToolSession
import com.google.aetherux.render.AgentToolSource
import com.google.aetherux.render.AgentTools
import com.google.aetherux.render.ClientAction
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.StateWriteSource
import com.google.aetherux.render.UiViewportState
import com.google.aetherux.render.UpbNode
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.collectFormData
import com.google.aetherux.render.findProtoAction
import com.google.aetherux.render.forEachFormMember
import com.google.aetherux.render.handleProtoAction
import com.google.aetherux.render.performButtonClick
import com.google.aetherux.render.upbFindById
import com.google.aetherux.render.writeGatedState
import com.google.aetherux.render.writeGatedTypedState
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import java.io.File
import java.util.Base64
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.yield
import org.json.JSONObject
import org.junit.Assert.assertThrows
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowLooper

/** Agent tools on Android (`AgentTools.kt` over `core/src/agent_tools.rs`). */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class AgentToolsTest : UiViewportCanvasTestBase() {

  private fun ident(name: String) =
    com.google.api.expr.v1alpha1.Expr.newBuilder()
      .setIdentExpr(com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName(name))
      .build()

  private fun searchTool(form: String = "") =
    com.google.aetherux.protocol.AgentToolDeclaration.newBuilder()
      .setName("search_flights")
      .setDescription("Search for flights.")
      .addParameters(
        com.google.aetherux.protocol.AgentToolParam.newBuilder()
          .setName("origin")
          .setType(com.google.aetherux.protocol.AgentToolParamType.AGENT_TOOL_PARAM_TYPE_STRING)
          .setRequired(true)
          .setBoundStateKey("origin")
      )
      .setOnExecute(protoAction("onExecute", setStateCmd("searched", "yes")))
      .setResultExpr(ident("origin"))
      .setSourceFormNodeId(form)
      .build()

  private class Session(
    val viewportState: UiViewportState,
    val store: StateStore,
    val dispatched: MutableList<Pair<ClientAction, String>>,
    val session: AgentToolSession,
  )

  private fun applied(
    tool: com.google.aetherux.protocol.AgentToolDeclaration,
    guard: Boolean = false,
  ): Session {
    val viewportState = trustedViewportState()
    val store = StateStore()
    val t = if (guard) tool.toBuilder().setAvailabilityGuard(ident("loggedIn")).build() else tool
    val screen =
      com.google.aetherux.protocol.UIScreen.newBuilder()
        .setScreenId("agent_tools_${t.sourceFormNodeId}_$guard")
        .setRoot(uiNode("root", nt("BOX")))
        .addAgentTools(t)
        .build()
    applySerializedLayout(TestLinker.linked(screen), viewportState, store)
    val dispatched = mutableListOf<Pair<ClientAction, String>>()
    val session = AgentToolSession(viewportState, store, { a, k -> dispatched += a to k }, {})
    return Session(viewportState, store, dispatched, session)
  }

  @Test
  fun catalogFollowsTheGuardAndTheAttachedScreen() {
    val s = applied(searchTool(), guard = true)
    val seen = mutableListOf<List<AgentTool>>()
    val handle = AgentTools.addListener { seen += it }
    try {
      assertThat(s.viewportState.agentToolsHasTools()).isTrue()
      AgentTools.attach(s.session)
      val tool = AgentTools.tools().single()
      assertThat(tool.wireName).isEqualTo("search_flights")
      assertThat(tool.available).isFalse()
      assertThat(tool.parametersJson).contains("\"boundStateKey\":\"origin\"")

      s.store.setState("loggedIn", "true")
      s.session.refresh()
      assertThat(AgentTools.tools().single().available).isTrue()

      AgentTools.detach(s.session)
      assertThat(AgentTools.tools()).isEmpty()
      assertThat(seen.last()).isEmpty()
    } finally {
      handle.close()
      AgentTools.detach(s.session)
      s.viewportState.close()
    }
  }

  @Test
  fun invokeWritesBoundStateDispatchesAndReturnsTheResult() = runBlocking {
    val s = applied(searchTool())
    try {
      val result = s.session.invoke("search_flights", """{"origin":"SFO"}""")
      assertThat(result).isEqualTo("SFO")
      assertThat(s.store.getState("origin")).isEqualTo("SFO")
      val (action, key) = s.dispatched.single()
      assertThat(action.trigger).isEqualTo("onExecute")
      assertThat(key).isEqualTo("agent:search_flights:0")

      val missing = runCatching { s.session.invoke("search_flights", "{}") }.exceptionOrNull()
      assertThat(missing).isInstanceOf(AgentToolException::class.java)
      assertThat(missing!!.message).contains("Missing required argument: origin")
      val unknown = runCatching { s.session.invoke("nope", "{}") }.exceptionOrNull()
      assertThat(unknown!!.message).contains("Unknown tool")
    } finally {
      s.viewportState.close()
    }
  }

  @Test
  fun formToolWithoutAutoSubmitWaitsForTheUsersSubmit() = runBlocking {
    val s = applied(searchTool(form = "flightForm"))
    try {
      val call = async { s.session.invoke("search_flights", """{"origin":"SFO"}""") }
      yield()
      assertThat(call.isCompleted).isFalse()
      assertThat(s.dispatched).isEmpty()
      assertThat(s.store.getState("origin")).isEqualTo("SFO")
      // The user edits the field, then submits the form.
      s.store.setState("origin", "OAK")
      s.session.onFormSubmitted("flightForm")
      // The tool's own `execute` runs with the submitted value; its result follows it.
      assertThat(call.await()).isEqualTo("OAK")
      assertThat(s.dispatched.single().second).isEqualTo("agent:search_flights:submit:0")

      // A newer call supersedes a pending one; closing the screen cancels the rest.
      val first = async { runCatching { s.session.invoke("search_flights", """{"origin":"A"}""") } }
      yield()
      val second = async {
        runCatching { s.session.invoke("search_flights", """{"origin":"B"}""") }
      }
      yield()
      assertThat(first.await().exceptionOrNull()!!.message).contains("Superseded")
      s.session.cancelPending("The screen closed.")
      assertThat(second.await().exceptionOrNull()!!.message).contains("closed")
    } finally {
      s.viewportState.close()
    }
  }

  @Test
  fun malformedBuffersAreRefusedNotThrown() {
    assertThat(AgentToolCodec.decodeInvocation(null).ok).isFalse()
    assertThat(AgentToolCodec.decodeInvocation(byteArrayOf(1)).ok).isFalse()
    assertThat(AgentToolCodec.decodeSubmission(byteArrayOf(9)).result).isEmpty()
    assertThat(AgentToolCodec.decodeCatalog(byteArrayOf(1, 0, 0, 0))).isEmpty()
    assertThrows(AgentToolException::class.java) {
      runBlocking { AgentTools.invoke("search_flights", "{}") }
    }
  }

  @Test
  fun unboundFormFieldIsFilledAndCollectedAfterInvoke() = runBlocking {
    val viewportState = trustedViewportState()
    val store = StateStore()
    try {
      val input = uiNode("city_in", nt("INPUT")) { it.setFormFieldName("departure_city") }
      val form =
        uiNode("ticketForm", nt("BOX")) {
          it.setSemanticTag(com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_FORM)
          it.addChildren(input)
        }
      val tool =
        com.google.aetherux.protocol.AgentToolDeclaration.newBuilder()
          .setName("book_ticket")
          .setDescription("Book a ticket.")
          .setSourceFormNodeId("ticketForm")
          .addParameters(
            com.google.aetherux.protocol.AgentToolParam.newBuilder()
              .setName("city")
              .setType(com.google.aetherux.protocol.AgentToolParamType.AGENT_TOOL_PARAM_TYPE_STRING)
              .setRequired(true)
              .setBoundNodeId("city_in")
          )
          .build()
      val screen =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setScreenId("agent_tools_unbound_form")
          .setRoot(uiNode("root", nt("BOX")) { it.addChildren(form) })
          .addAgentTools(tool)
          .build()
      applySerializedLayout(TestLinker.linked(screen), viewportState, store)
      // Simulate an existing empty live draft registered by a mounted unbound TextField.
      viewportState.registerFormField("ticketForm", "departure_city", "")
      val session = AgentToolSession(viewportState, store, { _, _ -> }, {})

      val call = async { session.invoke("book_ticket", """{"city":"SFO"}""") }
      yield()
      assertThat(collectFormData("ticketForm", viewportState, store))
        .containsEntry("departure_city", "SFO")
      session.onFormSubmitted("ticketForm")
      assertThat(call.await()).contains("\"city\":\"SFO\"")
    } finally {
      viewportState.close()
    }
  }

  @Test
  fun lazySubScreensExposeToolsInMountOrderWithRootWinning() = runBlocking {
    val rootVp = trustedViewportState()
    val subVp1 = trustedViewportState()
    val subVp2 = trustedViewportState()
    val store = StateStore()
    val rootDispatched = mutableListOf<String>()
    val sub1Dispatched = mutableListOf<String>()
    val sub2Dispatched = mutableListOf<String>()
    val rootSession = AgentToolSession(rootVp, store, { _, k -> rootDispatched += k }, {})
    try {
      // 1. Root without tools + guarded lazy sub-screen tool: listener activates and invokes sub1.
      val emptyRoot =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setScreenId("lazy_root_empty")
          .setRoot(uiNode("root", nt("BOX")))
          .build()
      applySerializedLayout(TestLinker.linked(emptyRoot), rootVp, store)

      val lazyGuarded =
        searchTool()
          .toBuilder()
          .setName("lazy_search")
          .setAvailabilityGuard(ident("loggedIn"))
          .build()
      val subScreen1 =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setScreenId("lazy_sub_1")
          .setRoot(uiNode("sub_root_1", nt("BOX")))
          .addAgentTools(lazyGuarded)
          .build()
      applySerializedLayout(TestLinker.linked(subScreen1), subVp1, store)

      AgentTools.attach(rootSession)
      assertThat(AgentTools.tools()).isEmpty()

      val sub1Handle =
        rootSession.addSource(AgentToolSource(subVp1, store, { _, k -> sub1Dispatched += k }, {}))
      assertThat(AgentTools.tools().map { it.wireName }).containsExactly("lazy_search")
      assertThat(AgentTools.tools().single().available).isFalse()

      store.setState("loggedIn", "true")
      org.robolectric.shadows.ShadowLooper.runUiThreadTasks()
      assertThat(AgentTools.tools().single().available).isTrue()

      assertThat(rootSession.invoke("lazy_search", """{"origin":"DEN"}""")).isEqualTo("DEN")
      assertThat(rootDispatched).isEmpty()
      assertThat(sub1Dispatched).containsExactly("agent:lazy_search:0")

      sub1Handle.close()
      assertThat(AgentTools.tools()).isEmpty()

      // 2. Duplicate wireName: root wins (even when guarded off), then mount order.
      store.setState("loggedIn", "")
      val rootGuarded =
        searchTool()
          .toBuilder()
          .setDescription("root_desc")
          .setAvailabilityGuard(ident("loggedIn"))
          .build()
      val rootWithTool =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setScreenId("lazy_root_with_tool")
          .setRoot(uiNode("root", nt("BOX")))
          .addAgentTools(rootGuarded)
          .build()
      applySerializedLayout(TestLinker.linked(rootWithTool), rootVp, store)

      val sub1Dup =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setScreenId("lazy_sub_dup_1")
          .setRoot(uiNode("sub_root_1", nt("BOX")))
          .addAgentTools(searchTool().toBuilder().setDescription("sub1_desc").build())
          .addAgentTools(
            searchTool(form = "sharedForm")
              .toBuilder()
              .setName("shared_lazy")
              .setDescription("first_lazy")
              .build()
          )
          .build()
      applySerializedLayout(TestLinker.linked(sub1Dup), subVp1, store)

      val sub2Dup =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setScreenId("lazy_sub_dup_2")
          .setRoot(uiNode("sub_root_2", nt("BOX")))
          .addAgentTools(
            searchTool(form = "sharedForm")
              .toBuilder()
              .setName("shared_lazy")
              .setDescription("second_lazy")
              .build()
          )
          .build()
      applySerializedLayout(TestLinker.linked(sub2Dup), subVp2, store)

      rootSession.refresh()
      val h1 =
        rootSession.addSource(AgentToolSource(subVp1, store, { _, k -> sub1Dispatched += k }, {}))
      val h2 =
        rootSession.addSource(AgentToolSource(subVp2, store, { _, k -> sub2Dispatched += k }, {}))

      val catalog = AgentTools.tools()
      assertThat(catalog.map { it.wireName })
        .containsExactly("search_flights", "shared_lazy")
        .inOrder()
      assertThat(catalog[0].description).isEqualTo("root_desc")
      assertThat(catalog[0].available).isFalse()
      assertThat(catalog[1].description).isEqualTo("first_lazy")

      // Guarded root tool is NOT shadowed by sub1's available duplicate.
      val refused =
        runCatching { rootSession.invoke("search_flights", """{"origin":"SFO"}""") }
          .exceptionOrNull()
      assertThat(refused!!.message).contains("not available")

      // Unmounting sub1 promotes sub2 for `shared_lazy` and fails sub1's waiting form call.
      val waitingSub1 = async {
        runCatching { rootSession.invoke("shared_lazy", """{"origin":"PDX"}""") }
      }
      yield()
      assertThat(waitingSub1.isCompleted).isFalse()
      // Submitting sub2's `sharedForm` does NOT release sub1's waiting call.
      AgentTools.onFormSubmitted(subVp2, "sharedForm")
      yield()
      assertThat(waitingSub1.isCompleted).isFalse()

      h1.close()
      assertThat(waitingSub1.await().exceptionOrNull()!!.message).contains("screen changed")
      assertThat(AgentTools.tools().last().description).isEqualTo("second_lazy")

      val waitingSub2 = async { rootSession.invoke("shared_lazy", """{"origin":"SEA"}""") }
      yield()
      AgentTools.onFormSubmitted(subVp2, "sharedForm")
      assertThat(waitingSub2.await()).isEqualTo("SEA")
      assertThat(sub2Dispatched).containsExactly("agent:shared_lazy:submit:0")
      h2.close()
    } finally {
      rootSession.dispose()
      AgentTools.detach(rootSession)
      subVp2.close()
      subVp1.close()
      rootVp.close()
    }
  }

  @Test
  fun attachingNewSessionCancelsAndDisposesSupersededSession(): Unit = runBlocking {
    val s1 = applied(searchTool(form = "flightForm"), guard = true)
    val s2 = applied(searchTool().toBuilder().setName("next_tool").build())
    try {
      s1.store.setState("loggedIn", "true")
      AgentTools.attach(s1.session)
      assertThat(AgentTools.tools().map { it.wireName }).containsExactly("search_flights")

      val waiting = async {
        runCatching { s1.session.invoke("search_flights", """{"origin":"SFO"}""") }
      }
      yield()
      assertThat(waiting.isCompleted).isFalse()

      // Overlapping Compose screen transition: incoming attach runs before outgoing detach.
      AgentTools.attach(s2.session)
      assertThat(waiting.await().exceptionOrNull()!!.message).contains("screen changed")
      assertThat(AgentTools.tools().map { it.wireName }).containsExactly("next_tool")

      // Mutating s1's store or detaching s1 later must not disturb s2's active catalog.
      s1.store.setState("loggedIn", "")
      org.robolectric.shadows.ShadowLooper.runUiThreadTasks()
      assertThat(AgentTools.tools().map { it.wireName }).containsExactly("next_tool")
      AgentTools.detach(s1.session)
      assertThat(AgentTools.tools().map { it.wireName }).containsExactly("next_tool")
    } finally {
      AgentTools.detach(s2.session)
      AgentTools.detach(s1.session)
      s2.viewportState.close()
      s1.viewportState.close()
    }
  }

  private fun findCorpusFile(relativeSuffix: String): File {
    for (prefix in listOf("", "../", "../../", "../../../")) {
      val f = File(prefix + relativeSuffix)
      if (f.exists()) return f
    }
    val srcDir = checkNotNull(System.getenv("TEST_SRCDIR"))
    return File(srcDir).walkTopDown().first {
      it.isFile && it.path.replace('\\', '/').endsWith(relativeSuffix)
    }
  }

  @Test
  fun replaysSharedAgentToolsConformanceCorpus(): Unit = runBlocking {
    val corpusFile = findCorpusFile("conformance/testdata/agent_tools_corpus.json")
    val corpus = JSONObject(corpusFile.readText())
    val cases = corpus.getJSONArray("cases")
    assertThat(cases.length()).isAtLeast(7)
    val context = RuntimeEnvironment.getApplication()

    for (caseIndex in 0 until cases.length()) {
      val testCase = cases.getJSONObject(caseIndex)
      val caseId = testCase.getString("id")
      val isTrusted = testCase.getBoolean("is_trusted")
      val store = StateStore()
      val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
      val rootVp = UiViewportState()
      val subSlots = LinkedHashMap<String, Pair<UiViewportState, AutoCloseable>>()
      val pendingCalls = HashMap<String, Deferred<Result<String>>>()
      var rootSession: AgentToolSession? = null

      fun loadIntoViewport(vpState: UiViewportState, pbBase64: String) {
        val pbBytes = Base64.getDecoder().decode(pbBase64)
        vpState.currentRoute = if (isTrusted) "/trusted" else "/guest"
        vpState.isTrusted = isTrusted
        store.setRouteTrusted(isTrusted)
        applySerializedLayout(pbBytes, vpState, store)
        vpState.isTrusted = isTrusted
        store.setRouteTrusted(isTrusted)
      }

      fun dispatchOn(vpState: UiViewportState): (ClientAction, String) -> Unit = { action, key ->
        handleProtoAction(
          action = action,
          stateStore = store,
          scope = scope,
          context = context,
          viewportState = vpState,
          currentPath = vpState.currentRoute,
          actionKey = key,
          userInitiated = false,
        )
      }

      try {
        store.setRouteTrusted(isTrusted)
        testCase.optJSONObject("initial_state")?.let { init ->
          for (key in init.keys()) {
            store.setState(key, init.getString(key))
          }
        }
        loadIntoViewport(rootVp, testCase.getString("screen_pb_base64"))
        val session = AgentToolSession(rootVp, store, dispatchOn(rootVp), {})
        rootSession = session
        AgentTools.attach(session)
        ShadowLooper.runUiThreadTasks()

        val steps = testCase.getJSONArray("steps")
        for (stepIdx in 0 until steps.length()) {
          val step = steps.getJSONObject(stepIdx)
          val op = step.getString("op")
          val ctx = "[$caseId step $stepIdx $op]"
          when (op) {
            "assert_catalog" -> {
              ShadowLooper.runUiThreadTasks()
              val cat = AgentTools.tools()
              val expectedAll =
                step.getJSONArray("all_wire_names").let { arr ->
                  (0 until arr.length()).map { arr.getString(it) }
                }
              val expectedAvail =
                step.getJSONArray("available_wire_names").let { arr ->
                  (0 until arr.length()).map { arr.getString(it) }
                }
              assertWithMessage("$ctx all_wire_names")
                .that(cat.map { it.wireName })
                .containsExactlyElementsIn(expectedAll)
                .inOrder()
              assertWithMessage("$ctx available_wire_names")
                .that(cat.filter { it.available }.map { it.wireName })
                .containsExactlyElementsIn(expectedAvail)
                .inOrder()
              step.optJSONArray("expected_tools")?.let { expTools ->
                if (expTools.length() > 0) {
                  assertWithMessage("$ctx expected_tools count")
                    .that(cat.size)
                    .isEqualTo(expTools.length())
                  for (i in 0 until expTools.length()) {
                    val exp = expTools.getJSONObject(i)
                    val got = cat[i]
                    assertWithMessage("$ctx tool[$i].name")
                      .that(got.name)
                      .isEqualTo(exp.getString("name"))
                    assertWithMessage("$ctx tool[$i].wireName")
                      .that(got.wireName)
                      .isEqualTo(exp.getString("wire_name"))
                    assertWithMessage("$ctx tool[$i].description")
                      .that(got.description)
                      .isEqualTo(exp.getString("description"))
                    assertWithMessage("$ctx tool[$i].available")
                      .that(got.available)
                      .isEqualTo(exp.getBoolean("available"))
                    assertWithMessage("$ctx tool[$i].consequentialHint")
                      .that(got.consequentialHint)
                      .isEqualTo(exp.optBoolean("consequential_hint", false))
                    assertWithMessage("$ctx tool[$i].readOnlyHint")
                      .that(got.readOnlyHint)
                      .isEqualTo(exp.optBoolean("read_only_hint", false))
                  }
                }
              }
            }
            "set_state" -> {
              val key = step.getString("key")
              val value = step.getString("value")
              if (step.optBoolean("is_json", false)) {
                store.writeGatedTypedState(
                  key = key,
                  value = value,
                  asJson = true,
                  source = StateWriteSource.LAYOUT_COMMAND,
                  trusted = true,
                )
              } else {
                store.setState(key, value)
              }
              ShadowLooper.runUiThreadTasks()
            }
            "edit_control" -> {
              val vpId = step.getString("viewport")
              val formId = step.getString("form_id")
              val stateKey = step.getString("state_key")
              val implicitKey = step.getString("implicit_state_key")
              val value = step.getString("value")
              if (stateKey.isNotEmpty()) {
                store.writeGatedState(
                  key = stateKey,
                  value = value,
                  source = StateWriteSource.LAYOUT_COMMAND,
                  trusted = isTrusted,
                )
              } else if (implicitKey.isNotEmpty()) {
                val slotVp = if (vpId == "root") rootVp else subSlots[vpId]?.first
                assertWithMessage("$ctx slot viewport '$vpId'").that(slotVp).isNotNull()
                slotVp!!.registerFormField(formId, implicitKey, value)
              }
              ShadowLooper.runUiThreadTasks()
            }
            "assert_state" -> {
              val expected = step.getJSONObject("expected")
              for (key in expected.keys()) {
                val exp = expected.getString(key)
                val actual = store.getState(key)
                if (exp == "__ABSENT__") {
                  assertWithMessage("$ctx state[$key] should be absent").that(actual).isNull()
                } else {
                  assertWithMessage("$ctx state[$key]").that(actual).isEqualTo(exp)
                }
              }
            }
            "invoke_ok" -> {
              val res = session.invoke(step.getString("tool"), step.getString("args_json"))
              ShadowLooper.runUiThreadTasks()
              assertWithMessage(ctx).that(res).isEqualTo(step.getString("expected_result"))
            }
            "invoke_err" -> {
              val err =
                runCatching { session.invoke(step.getString("tool"), step.getString("args_json")) }
                  .exceptionOrNull()
              ShadowLooper.runUiThreadTasks()
              assertWithMessage("$ctx expected error").that(err).isNotNull()
              assertWithMessage(ctx)
                .that(err!!.message)
                .contains(step.getString("expected_error_substring"))
            }
            "start_pending_invoke" -> {
              val callId = step.getString("call_id")
              val tool = step.getString("tool")
              val argsJson = step.getString("args_json")
              val deferred = async { runCatching { session.invoke(tool, argsJson) } }
              yield()
              ShadowLooper.runUiThreadTasks()
              pendingCalls[callId] = deferred
            }
            "assert_pending" -> {
              val callId = step.getString("call_id")
              val deferred = checkNotNull(pendingCalls[callId]) { "$ctx missing call $callId" }
              assertWithMessage("$ctx call '$callId' should still be pending")
                .that(deferred.isCompleted)
                .isFalse()
            }
            "submit_form" -> {
              val vpId = step.getString("viewport")
              val formId = step.getString("form_id")
              val slotVp = if (vpId == "root") rootVp else subSlots[vpId]?.first
              if (slotVp != null) {
                val vp = slotVp.getRawHandleOrZero()
                val formNode = upbFindById(vp, formId)
                if (formNode.isValid) {
                  var submitBtn: UpbNode? = null
                  forEachFormMember(formId, vp) { member ->
                    if (submitBtn == null && member.buttonType(vp) == 2) {
                      submitBtn = member
                    }
                  }
                  if (submitBtn != null) {
                    performButtonClick(
                      node = submitBtn!!,
                      vp = vp,
                      buttonTypeCode = 2,
                      eagerTargetFormId = formId,
                      hasClickActions = false,
                      nav = null,
                      stateStore = store,
                      viewportState = slotVp,
                      scope = scope,
                      navigationListener = null,
                      layoutCache = null,
                      namespace = "default",
                      context = context,
                      onStateChanged = null,
                      engine = null,
                      currentPath = slotVp.currentRoute,
                    )
                  } else {
                    formNode.findProtoAction(vp, "onSubmit", viewportState = slotVp)?.let { act ->
                      dispatchOn(slotVp)(act, "$formId:onSubmit")
                    }
                    AgentTools.onFormSubmitted(slotVp, formId)
                  }
                } else {
                  AgentTools.onFormSubmitted(slotVp, formId)
                }
              }
              yield()
              ShadowLooper.runUiThreadTasks()
            }
            "await_call_ok" -> {
              val callId = step.getString("call_id")
              val outcome = checkNotNull(pendingCalls[callId]).await()
              ShadowLooper.runUiThreadTasks()
              assertWithMessage("$ctx unexpected error: ${outcome.exceptionOrNull()}")
                .that(outcome.isSuccess)
                .isTrue()
              assertWithMessage(ctx)
                .that(outcome.getOrThrow())
                .isEqualTo(step.getString("expected_result"))
            }
            "await_call_err" -> {
              val callId = step.getString("call_id")
              val outcome = checkNotNull(pendingCalls[callId]).await()
              ShadowLooper.runUiThreadTasks()
              val err = outcome.exceptionOrNull()
              assertWithMessage("$ctx expected error").that(err).isNotNull()
              assertWithMessage(ctx)
                .that(err!!.message)
                .contains(step.getString("expected_error_substring"))
            }
            "mount_sub_screen" -> {
              val slotId = step.getString("slot")
              val subId = step.getString("sub_screen_id")
              val subPb =
                testCase
                  .getJSONObject("sub_screens")
                  .getJSONObject(subId)
                  .getString("screen_pb_base64")
              val existing = subSlots[slotId]
              if (existing != null) {
                loadIntoViewport(existing.first, subPb)
              } else {
                val subVp = UiViewportState()
                loadIntoViewport(subVp, subPb)
                val handle = session.addSource(AgentToolSource(subVp, store, dispatchOn(subVp), {}))
                subSlots[slotId] = subVp to handle
              }
              yield()
              ShadowLooper.runUiThreadTasks()
            }
            "unmount_sub_screen" -> {
              val slotId = step.getString("slot")
              subSlots.remove(slotId)?.let { (subVp, handle) ->
                handle.close()
                subVp.close()
              }
              yield()
              ShadowLooper.runUiThreadTasks()
            }
            "replace_root_screen" -> {
              val subId = step.getString("sub_screen_id")
              val subPb =
                testCase
                  .getJSONObject("sub_screens")
                  .getJSONObject(subId)
                  .getString("screen_pb_base64")
              loadIntoViewport(rootVp, subPb)
              yield()
              ShadowLooper.runUiThreadTasks()
            }
            else -> error("$ctx unhandled step op '$op'")
          }
        }
      } finally {
        for (deferred in pendingCalls.values) {
          deferred.cancel()
        }
        rootSession?.let {
          it.dispose()
          AgentTools.detach(it)
        }
        for ((subVp, handle) in subSlots.values) {
          handle.close()
          subVp.close()
        }
        scope.cancel()
        ShadowLooper.runUiThreadTasks()
        rootVp.close()
        store.close()
      }
    }
  }
}

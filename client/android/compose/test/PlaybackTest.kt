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

package com.google.aetherux

import com.google.aetherux.render.Playback
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import org.json.JSONObject
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/**
 * [Playback] against `conformance/testdata/playback_corpus.json`, the corpus the core, web and iOS
 * playbacks run too.
 */
@RunWith(RobolectricTestRunner::class)
class PlaybackTest {
  @Test
  fun conformanceCorpus() {
    val corpus = JSONObject(findFile("conformance/testdata/playback_corpus.json").readText())
    val cases = corpus.getJSONArray("cases")
    assertThat(cases.length()).isAtLeast(10)
    for (c in 0 until cases.length()) {
      val case = cases.getJSONObject(c)
      val name = case.getString("name")
      val playback = Playback()
      val steps = case.getJSONArray("steps")
      for (s in 0 until steps.length()) {
        val step = steps.getJSONObject(s)
        val input = step.getJSONObject("in")
        val inputs =
          Playback.Inputs(
            tMs = input.optDouble("t", 0.0),
            durationMs = input.optDouble("duration", case.optDouble("duration", 1000.0)),
            progress = if (input.has("progress")) input.getDouble("progress") else null,
            progressStart = input.optDouble("start", 0.0),
            progressEnd = input.optDouble("end", 1.0),
            speed = input.optDouble("speed", 1.0),
            state = Playback.State.parse(input.optString("state", "playing")),
            looping = input.optBoolean("loop", false),
          )
        val got = playback.advance(inputs)
        val want = step.getJSONObject("out")
        val ctx = "$name step $s: $inputs -> $got"
        assertWithMessage(ctx).that(got.progress).isWithin(1e-9).of(want.getDouble("progress"))
        assertWithMessage("$ctx playing").that(got.playing).isEqualTo(want.getBoolean("playing"))
        assertWithMessage("$ctx completed")
          .that(got.completed)
          .isEqualTo(want.getBoolean("completed"))
        assertWithMessage("$ctx stopped").that(got.stopped).isEqualTo(want.getBoolean("stopped"))
        assertWithMessage("$ctx loops").that(got.loops).isEqualTo(want.getInt("loops"))
      }
    }
  }

  @Test
  fun parsesPlaybackState() {
    assertThat(Playback.State.parse("playing")).isEqualTo(Playback.State.PLAYING)
    assertThat(Playback.State.parse("PAUSED")).isEqualTo(Playback.State.PAUSED)
    assertThat(Playback.State.parse(null)).isEqualTo(Playback.State.STOPPED)
    assertThat(Playback.State.parse("bogus")).isEqualTo(Playback.State.STOPPED)
  }

  private fun findFile(relativeSuffix: String): java.io.File {
    for (prefix in listOf("", "../", "../../", "../../../")) {
      val f = java.io.File(prefix + relativeSuffix)
      if (f.exists()) return f
    }
    val srcDir = checkNotNull(System.getenv("TEST_SRCDIR"))
    return java.io.File(srcDir).walkTopDown().first {
      it.isFile && it.path.replace('\\', '/').endsWith(relativeSuffix)
    }
  }
}

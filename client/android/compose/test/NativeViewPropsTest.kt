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

import com.google.aetherux.render.NativeViewProps
import com.google.common.truth.Truth.assertThat
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** Typed native view props (native_views/README.md §6.1) over `component_props` text. */
@RunWith(RobolectricTestRunner::class)
class NativeViewPropsTest {
  @Test
  fun scalars() {
    val p =
      NativeViewProps(
        mapOf("n" to " 1.5 ", "i" to "3", "t" to "true", "f" to "0", "s" to "hi", "bad" to "NaN")
      )
    assertThat(p.number("n")).isEqualTo(1.5)
    assertThat(p.int("i")).isEqualTo(3)
    assertThat(p.boolean("t")).isTrue()
    assertThat(p.boolean("f")).isFalse()
    assertThat(p.boolean("s")).isNull()
    assertThat(p.string("s")).isEqualTo("hi")
    assertThat(p.number("bad")).isNull()
    assertThat(p.number("missing")).isNull()
    assertThat(p.has("s")).isTrue()
  }

  @Test
  fun structuredValues() {
    val p =
      NativeViewProps(
        mapOf(
          "overrides" to
            """[{"keyPath":["Heart","**"],"property":"color","value":"#FF0000"},{"value":12.5}]""",
          "obj" to """{"a":{"b":[true,null,-2e1]},"s":"x\"y\u00e9"}""",
          "broken" to """[1, 2""",
        )
      )
    val list = p.list("overrides")!!
    assertThat(list).hasSize(2)
    @Suppress("UNCHECKED_CAST") val first = list[0] as Map<String, Any?>
    assertThat(first["keyPath"]).isEqualTo(listOf("Heart", "**"))
    assertThat(first["property"]).isEqualTo("color")
    @Suppress("UNCHECKED_CAST") val second = list[1] as Map<String, Any?>
    assertThat(second["value"]).isEqualTo(12.5)
    val obj = p.obj("obj")!!
    assertThat(obj["a"]).isEqualTo(mapOf("b" to listOf(true, null, -20.0)))
    assertThat(obj["s"]).isEqualTo("x\"y\u00e9")
    assertThat(p.json("broken")).isNull()
    assertThat(p.list("obj")).isNull()
  }
}

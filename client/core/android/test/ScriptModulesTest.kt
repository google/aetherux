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

package com.google.aetherux.render

import com.google.common.truth.Truth.assertThat
import org.junit.Assert.assertThrows
import org.junit.BeforeClass
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** [ScriptModules] over the real JNI core: registration, calls, the wire format and errors. */
@RunWith(RobolectricTestRunner::class)
class ScriptModulesTest {
  companion object {
    @BeforeClass
    @JvmStatic
    fun setupNativeLibraries() {
      System.loadLibrary("aether_client_core_shared")
    }
  }

  @Test
  fun registersAndCallsAModule() {
    ScriptModules.register(
      "@test/kt",
      listOf(
        "globalThis.add = (a, b) => a + b;",
        "globalThis.echo = (x) => x; globalThis.len = (b) => b.length;",
      ),
      limitsJson = """{"callCeilingMs": 1000}""",
    )
    try {
      val n =
        ScriptModules.call(
          "@test/kt",
          "add",
          listOf(ScriptModules.Arg.Number(2.0), ScriptModules.Arg.Number(3.0)),
        )
      assertThat(n).isEqualTo(ScriptModules.Value.Number(5.0))
      assertThat(ScriptModules.call("@test/kt", "echo", listOf(ScriptModules.Arg.Str("hé"))))
        .isEqualTo(ScriptModules.Value.Str("hé"))
      assertThat(
          ScriptModules.call("@test/kt", "echo", listOf(ScriptModules.Arg.Json("""{"a":1}""")))
        )
        .isEqualTo(ScriptModules.Value.Json("""{"a":1}"""))
      assertThat(
          ScriptModules.call("@test/kt", "len", listOf(ScriptModules.Arg.Bytes(ByteArray(7))))
        )
        .isEqualTo(ScriptModules.Value.Number(7.0))
      val bytes =
        ScriptModules.call("@test/kt", "echo", listOf(ScriptModules.Arg.Bytes(byteArrayOf(1, 2))))
      assertThat((bytes as ScriptModules.Value.Bytes).value.toList())
        .containsExactly(1.toByte(), 2.toByte())
      val err =
        assertThrows(ScriptModules.ScriptModuleException::class.java) {
          ScriptModules.call("@test/kt", "missing")
        }
      assertThat(err).hasMessageThat().isNotEmpty()
    } finally {
      ScriptModules.unregister("@test/kt")
    }
    assertThrows(ScriptModules.ScriptModuleException::class.java) {
      ScriptModules.call("@test/kt", "add")
    }
  }

  @Test
  fun reportsRegistrationErrors() {
    val err =
      assertThrows(ScriptModules.ScriptModuleException::class.java) {
        ScriptModules.register("bad name!", listOf("1"))
      }
    assertThat(err).hasMessageThat().contains("invalid module name")
    assertThrows(ScriptModules.ScriptModuleException::class.java) {
      ScriptModules.registerKernelLibrary(
        "@test/k",
        "libdoes_not_exist.so",
        tableSymbol = "test_kernels_table",
        abiSymbol = "test_kernels_abi_version",
        freeSymbol = "test_kernel_free",
      )
    }
  }

  @Test
  fun wireFormatMatchesTheCore() {
    assertThat(ScriptModules.encodeStrings(listOf("ab")).map { it.toInt() })
      .containsExactly(1, 0, 0, 0, 2, 0, 0, 0, 'a'.code, 'b'.code)
      .inOrder()
    assertThat(ScriptModules.decodeResult(byteArrayOf(0))).isEqualTo(ScriptModules.Value.Undefined)
    val err =
      assertThrows(ScriptModules.ScriptModuleException::class.java) {
        ScriptModules.decodeResult(
          byteArrayOf(-1, 2, 0, 0, 0, 'n'.code.toByte(), 'o'.code.toByte())
        )
      }
    assertThat(err).hasMessageThat().isEqualTo("no")
    assertThrows(ScriptModules.ScriptModuleException::class.java) {
      ScriptModules.decodeResult(byteArrayOf(3, 9, 0, 0, 0))
    }
  }
}

/*
 * Copyright 2026 Google LLC
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */
@file:Suppress("PackageName")

package com.google.aetherux

import com.google.aetherux.devtools.DevLinker
import com.google.aetherux.protocol.UINode
import com.google.aetherux.protocol.UIScreen
import com.google.aetherux.render.LayoutCache
import java.io.File

/**
 * Links the screens the tests mount, the way the bundler and the server link the screens they ship.
 *
 * The client styles nodes only through the linked style table: a node's inline `layout_style` /
 * `hover_style` / `active_style` is not a styling path. A test that builds a screen in code passes
 * it through [linked] before mounting it; one that mounts a route golden mounts its linked twin,
 * [TestLinker.goldenRoute]. Both load the table their screens name before returning.
 */
object TestLinker {
  /** The serialized `UIScreen` [screen] linked, with the process table loaded. */
  @JvmStatic fun linked(screen: ByteArray): ByteArray = DevLinker.link(screen)

  /** [linked] for a `UIScreen` message. */
  @JvmStatic fun linked(screen: UIScreen): ByteArray = linked(screen.toByteArray())

  /** [linked] for a screen whose root is [root]. */
  @JvmStatic
  fun linkedRoot(root: UINode): ByteArray = linked(UIScreen.newBuilder().setRoot(root).build())

  /**
   * [node] linked, for a `TreePatch` that patches it in (a server links the nodes it patches in as
   * it links whole screens).
   */
  @JvmStatic fun linkedNode(node: UINode): UINode = UIScreen.parseFrom(linkedRoot(node)).root

  /**
   * The linked twin of the route golden [compiledPath] (a runfiles path under
   * `compilers/jsx/testdata/golden/`, or `core/test/search_dashboard.pb`), as native clients
   * receive it: built by `//compilers/jsx:route_goldens_native`, after loading the table all of
   * them link into.
   */
  @JvmStatic
  fun goldenRoute(compiledPath: String): ByteArray {
    val native =
      when {
        compiledPath.endsWith("search_dashboard.pb") -> "compilers/jsx/native/search_dashboard.pb"
        else ->
          compiledPath
            .replace("compilers/jsx/testdata/golden/", "compilers/jsx/native/")
            .replace("compilers/md/testdata/golden/", "compilers/jsx/native/")
      }
    check(LayoutCache.loadStyleTable(runfile("compilers/jsx/native/style_table.pb").readBytes())) {
      "the client rejected the route goldens' style table"
    }
    return runfile(native).readBytes()
  }

  /**
   * The runfile whose runfiles path is [rel] or ends with `/[rel]`, looked up in the runfiles
   * manifest.
   */
  private fun manifestRunfile(rel: String): File? {
    val srcDir = System.getenv("TEST_SRCDIR")
    val manifest =
      listOfNotNull(System.getenv("RUNFILES_DIR"), srcDir)
        .map { File(it, "MANIFEST") }
        .firstOrNull { it.isFile } ?: return null
    manifest.useLines { lines ->
      for (line in lines) {
        val fields = line.split(' ', limit = 2)
        if (fields[0] == rel || fields[0].endsWith("/$rel")) {
          val linked = srcDir?.let { File(it, fields[0]) }
          return linked?.takeIf { it.exists() } ?: fields.getOrNull(1)?.let(::File) ?: linked
        }
      }
    }
    return null
  }

  private fun runfile(rel: String): File {
    val roots =
      listOfNotNull(
        System.getenv("TEST_SRCDIR")?.let { srcDir ->
          System.getenv("TEST_WORKSPACE")?.let { File(srcDir, it).path } ?: srcDir
        },
        ".",
      )
    for (root in roots) {
      val file = File(root, rel)
      if (file.isFile) return file
    }
    manifestRunfile(rel)
      ?.takeIf { it.isFile }
      ?.let {
        return it
      }
    val srcDir = System.getenv("TEST_SRCDIR") ?: error("no runfile $rel (looked under $roots)")
    return File(srcDir).walkTopDown().firstOrNull { it.isFile && it.path.endsWith("/$rel") }
      ?: error("no runfile $rel under $srcDir")
  }
}

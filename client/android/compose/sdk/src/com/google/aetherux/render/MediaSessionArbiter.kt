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
 * Media session ownership (STATE_SEMANTICS.md §23): which media node owns the app's one media
 * session. The same machine as the core's `media_session::MediaSessionArbiter`
 * (`core/src/media_session.rs`), the web runtime's `media_session.ts` and iOS's
 * `MediaSessionArbiter`, held to it by `conformance/testdata/media_session_corpus.json`.
 *
 * [MediaSessions] feeds it and applies each [Step]. Not thread-safe: call it on the main thread.
 */
class MediaSessionArbiter {
  /** `MediaPipPolicy`, after clamping. */
  enum class PipMode {
    NEVER,
    MANUAL,
    AUTO;

    companion object {
      /** From the `MediaPipPolicy` number; anything else is [NEVER]. */
      @JvmStatic
      fun fromNumber(n: Int): PipMode =
        when (n) {
          1 -> MANUAL
          2 -> AUTO
          else -> NEVER
        }

      @JvmStatic
      fun parse(s: String?): PipMode =
        when (s) {
          "manual" -> MANUAL
          "auto" -> AUTO
          else -> NEVER
        }
    }
  }

  /** What a mounted media node may do, already clamped to policy and trust. */
  data class Caps(
    val session: Boolean = false,
    val backgroundAudio: Boolean = false,
    val pip: PipMode = PipMode.NEVER,
    val video: Boolean = true,
  )

  /** What the platform does after one step. */
  data class Step(
    val owner: String? = null,
    val pause: List<String> = emptyList(),
    val enterPip: String? = null,
    val exitPip: String? = null,
    val route: String? = null,
  )

  private class NodeState(
    var caps: Caps = Caps(),
    var playing: Boolean = false,
    var muted: Boolean = false,
    var pip: Boolean = false,
  )

  private class Out {
    val pause = sortedSetOf<String>()
    var enterPip: String? = null
    var exitPip: String? = null
    var route: String? = null
  }

  private val nodes = sortedMapOf<String, NodeState>()
  private var background = false

  /** The current owner. */
  var owner: String? = null
    private set

  /** Whether [id] is in picture-in-picture. */
  fun inPip(id: String): Boolean = nodes[id]?.pip == true

  /** A media node mounted, or its capabilities changed. */
  fun mount(id: String, caps: Caps): Step {
    val out = Out()
    val node = nodes.getOrPut(id) { NodeState() }
    node.caps = caps
    if (!caps.session && owner == id) {
      owner = null
      if (node.pip) out.exitPip = id
    }
    return finish(out)
  }

  /** The node started playing (`onPlay`). */
  fun play(id: String, muted: Boolean): Step {
    val out = Out()
    val node = nodes.getOrPut(id) { NodeState() }
    node.playing = true
    node.muted = muted
    claim(id, out)
    enforceBackground(id, out)
    return finish(out)
  }

  /** The node paused or ended. */
  fun pause(id: String): Step {
    nodes[id]?.playing = false
    return finish(Out())
  }

  /** The node was muted or unmuted. */
  fun setMuted(id: String, muted: Boolean): Step {
    val out = Out()
    val node = nodes[id] ?: return finish(out)
    node.muted = muted
    if (node.playing) claim(id, out)
    return finish(out)
  }

  /** The node unmounted; [movedTo] names the node a shared-element transition moved it to. */
  fun unmount(id: String, movedTo: String? = null): Step {
    val out = Out()
    val gone = nodes.remove(id) ?: return finish(out)
    val target = movedTo?.takeIf { it != id && nodes.containsKey(it) }
    if (owner == id) {
      val next = target?.let { nodes[it] }
      if (next != null && next.caps.session) {
        next.playing = next.playing || gone.playing
        next.muted = gone.muted
        next.pip = next.pip || gone.pip
        owner = target
      } else {
        owner = null
        if (gone.pip) out.exitPip = id
      }
    } else if (gone.pip) {
      out.exitPip = id
    }
    return finish(out)
  }

  /** A remote, headset or lock-screen command: where it goes (null ignores it). */
  fun remote(): Step {
    val out = Out()
    out.route = owner
    return finish(out)
  }

  /** The app went to the background. */
  fun background(): Step {
    val out = Out()
    background = true
    for ((id, node) in nodes) {
      if (!node.playing || node.pip) continue
      val isOwner = owner == id
      if (isOwner && node.caps.video && node.caps.pip == PipMode.AUTO) {
        out.enterPip = id
      } else if (!(isOwner && node.caps.backgroundAudio)) {
        node.playing = false
        out.pause.add(id)
      }
    }
    return finish(out)
  }

  /** The app came back to the foreground. */
  fun foreground(): Step {
    background = false
    return finish(Out())
  }

  /** The platform reports that [id] entered or left picture-in-picture. */
  fun pipChanged(id: String, active: Boolean): Step {
    val out = Out()
    val node = nodes[id] ?: return finish(out)
    node.pip = active && node.caps.pip != PipMode.NEVER
    if (!active && background && node.playing && !(owner == id && node.caps.backgroundAudio)) {
      node.playing = false
      out.pause.add(id)
    }
    return finish(out)
  }

  private fun claim(id: String, out: Out) {
    val node = nodes[id] ?: return
    if (!node.caps.session || node.muted || owner == id) return
    val prev = owner
    owner = id
    val p = prev?.let { nodes[it] } ?: return
    if (p.playing) {
      p.playing = false
      out.pause.add(prev)
    }
    if (p.pip) out.exitPip = prev
  }

  private fun enforceBackground(id: String, out: Out) {
    if (!background) return
    val node = nodes[id] ?: return
    if (!node.pip && !(owner == id && node.caps.backgroundAudio)) {
      node.playing = false
      out.pause.add(id)
    }
  }

  private fun finish(out: Out): Step =
    Step(
      owner = owner,
      pause = out.pause.toList(),
      enterPip = out.enterPip,
      exitPip = out.exitPip,
      route = out.route,
    )
}

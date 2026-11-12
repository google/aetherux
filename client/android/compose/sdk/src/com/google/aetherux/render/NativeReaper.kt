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

import androidx.annotation.VisibleForTesting
import java.util.concurrent.CountDownLatch
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException
import java.util.concurrent.atomic.AtomicLong

/**
 * Releases native peers off the thread that closed them.
 *
 * Closing a native-backed object usually happens on the UI thread (a view detaching, a screen being
 * torn down), but freeing its native side can take locks a background thread holds and release JNI
 * global references, which is work the UI thread should not wait on. Owners therefore make
 * themselves unusable synchronously -- marking themselves closed and dropping their handle -- and
 * hand the native free here.
 *
 * Frees run in submission order on one daemon thread, [THREAD_NAME]. It is a Java thread, so the
 * frees may make JNI calls. The Rust core drops viewport arenas on its own reaper thread; this one
 * serves the Kotlin owners.
 */
object NativeReaper {
  /** Name of the thread every free runs on. */
  const val THREAD_NAME = "aether-native-reaper"

  private val released = AtomicLong()

  private val executor: ExecutorService by lazy {
    Executors.newSingleThreadExecutor { task ->
      Thread(task, THREAD_NAME).apply { isDaemon = true }
    }
  }

  /**
   * Runs [free] on the reaper thread, after every free queued before it.
   *
   * The caller must not use the native peer [free] releases after this call. Should the executor
   * ever refuse the task, the free runs on the calling thread rather than leaking.
   */
  internal fun release(free: Runnable) {
    val task = Runnable {
      try {
        free.run()
      } catch (t: Throwable) {
        Log.e("native free failed", t)
      } finally {
        released.incrementAndGet()
      }
    }
    try {
      executor.execute(task)
    } catch (_: RejectedExecutionException) {
      task.run()
    }
  }

  /** Number of frees [release] has completed. */
  @VisibleForTesting fun releasedCount(): Long = released.get()

  /**
   * Waits up to [timeoutMillis] for every free queued before this call to finish, and returns
   * whether they all did.
   */
  @VisibleForTesting
  @JvmOverloads
  fun drain(timeoutMillis: Long = 10_000L): Boolean =
    try {
      executor.submit {}.get(timeoutMillis, TimeUnit.MILLISECONDS)
      true
    } catch (_: TimeoutException) {
      false
    }

  /**
   * Parks the reaper thread until the returned latch is counted down, so a test can observe a free
   * that has been queued but has not run. Always count the latch down, or later frees never run.
   */
  @VisibleForTesting
  fun holdForTest(): CountDownLatch {
    val hold = CountDownLatch(1)
    val parked = CountDownLatch(1)
    executor.execute {
      parked.countDown()
      hold.await()
    }
    parked.await()
    return hold
  }
}

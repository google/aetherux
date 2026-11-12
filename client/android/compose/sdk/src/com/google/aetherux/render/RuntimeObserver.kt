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

import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * In-App Telemetry & Crash Observer for Aether Android Runtime. Captures RemoteCompose render
 * failures, expression evaluation errors, and fatal unhandled JVM exceptions, piping them directly
 * to aether_server.
 */
object RuntimeObserver {
  private val executor = Executors.newSingleThreadExecutor()
  // No default: an unconfigured observer has nowhere to send telemetry, and on a
  // release build it must not fall back to the emulator loopback. `RuntimeEnv`
  // supplies that fallback, and only for a debuggable build.
  private var serverBaseUrl: String? = null

  /** Connect and read timeout for ordinary telemetry, which is already off the caller's thread. */
  private const val LOG_TIMEOUT_MS = 2000

  /** Connect and read timeout for a fatal report, which a dying process cannot wait long for. */
  private const val FATAL_TIMEOUT_MS = 500

  /** The longest the crashing thread will wait for its report to be delivered. */
  private const val FATAL_WAIT_MS = 1000L

  /** Set by [init]; guards against chaining a second handler onto the first. */
  private val handlerInstalled = AtomicBoolean(false)

  /**
   * Where a fatal report is written.
   *
   * A seam, so a test can observe which thread the report is produced on and how long the crashing
   * thread is willing to wait for it. Production always uses the default.
   */
  internal var fatalReportSink: (String, String, String, String?) -> Unit =
    { level, tag, message, stack ->
      dispatchLogSync(level, tag, message, stack, FATAL_TIMEOUT_MS)
    }

  fun init(baseUrl: String) {
    this.serverBaseUrl = baseUrl.trimEnd('/')

    // Installed once. Every call used to install a fresh handler closing over
    // whatever handler it found, so a second `init` chained onto the first and
    // reported the same crash twice; a caller that re-inited per screen would
    // have built a chain as long as its navigation history, each link doing its
    // own bounded network wait before delegating to the next.
    if (!handlerInstalled.compareAndSet(false, true)) return

    val existingHandler = Thread.getDefaultUncaughtExceptionHandler()
    Thread.setDefaultUncaughtExceptionHandler { thread, throwable ->
      try {
        dispatchFatalCrash(thread, throwable)
      } catch (e: Exception) {
        Log.e("Failed to dispatch fatal crash", e)
      } finally {
        existingHandler?.uncaughtException(thread, throwable)
      }
    }
  }

  fun logError(tag: String, message: String, throwable: Throwable? = null) {
    val stack = throwable?.stackTraceToString()
    dispatchLog("ERROR", tag, message, stack)
  }

  fun logWarn(tag: String, message: String) {
    dispatchLog("WARN", tag, message, null)
  }

  /**
   * Reports a fatal crash without doing network I/O on the crashing thread.
   *
   * This used to POST synchronously, right here, with a 2s connect plus a 2s read, on a thread that
   * is already unwinding to its death -- so a crash with an unreachable server took four seconds to
   * reach the handler that actually reports it, and longer if the socket stalled in a way those
   * timeouts did not cover.
   *
   * The work cannot go on [executor] either: that queue may already hold ordinary log lines, and a
   * fatal report must not wait behind them.
   *
   * Some blocking is unavoidable. The process is about to be killed, so a pure fire-and-forget
   * report would usually die before the socket opened. The wait is bounded at [FATAL_WAIT_MS] and
   * the default handler runs whether or not the report got out.
   */
  private fun dispatchFatalCrash(thread: Thread, throwable: Throwable) {
    val stack = throwable.stackTraceToString()
    val message = throwable.message ?: throwable.javaClass.simpleName
    val reporter =
      Thread(
        {
          fatalReportSink(
            "FATAL",
            "AndroidCrash",
            "Uncaught exception on thread ${thread.name}: $message",
            stack,
          )
        },
        "aether-fatal-report",
      )
    reporter.isDaemon = true
    reporter.start()
    try {
      reporter.join(FATAL_WAIT_MS)
    } catch (_: InterruptedException) {
      // The crashing thread was interrupted while waiting. Give up on the
      // report and restore the flag for whatever unwinds next.
      Thread.currentThread().interrupt()
    }
  }

  private fun dispatchLog(level: String, tag: String, message: String, stack: String?) {
    executor.execute { dispatchLogSync(level, tag, message, stack) }
  }

  private fun dispatchLogSync(
    level: String,
    tag: String,
    message: String,
    stack: String?,
    timeoutMs: Int = LOG_TIMEOUT_MS,
  ) {
    var conn: HttpURLConnection? = null
    try {
      val base = RuntimeEnv.baseUrlOrNull(serverBaseUrl) ?: return
      val url = URL("$base/_aether/api/dev/logs")
      conn =
        (url.openConnection() as HttpURLConnection).apply {
          requestMethod = "POST"
          setRequestProperty("Content-Type", "application/x-protobuf")
          connectTimeout = timeoutMs
          readTimeout = timeoutMs
          doOutput = true
        }

      val batch = buildLogBatch(level, tag, message, stack)
      conn.outputStream.use { os -> os.write(batch.toByteArray()) }
      conn.responseCode // Read to flush
    } catch (e: Exception) {
      // Every dispatched log reaches this path, and off a developer's machine there is no
      // server listening, so this fails for all of them. A warning here would be one line
      // of logcat per log line the app ever writes, which is why it only traces.
      Log.v { "Could not send log to Aether server: ${e.message}" }
    } finally {
      // Released explicitly: the socket is pooled by keep-alive otherwise,
      // and a telemetry sink that is failing is precisely the case where
      // those sockets accumulate.
      conn?.disconnect()
    }
  }

  /**
   * Builds the wire body for `POST /_aether/api/dev/logs`.
   *
   * The server accepts a `ClientLogBatch` protobuf message on that endpoint, encoded via UPB in
   * Rust (`DirectJniBridge.nativeEncodeClientLogBatch`).
   */
  internal fun buildLogBatch(
    level: String,
    tag: String,
    message: String,
    stack: String?,
  ): ClientLogBatchPayload {
    val rawBytes =
      DirectJniBridge.nativeEncodeClientLogBatch(level, tag, "android:client", message, stack)
        ?: ByteArray(0)
    val entry =
      ClientLogEntryPayload(
        level = level,
        tag = tag,
        source = "android:client",
        message = message,
        _stack = stack,
      )
    return ClientLogBatchPayload(rawBytes = rawBytes, entriesList = listOf(entry))
  }
}

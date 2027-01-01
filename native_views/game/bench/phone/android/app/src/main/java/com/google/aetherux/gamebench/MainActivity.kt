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

package com.google.aetherux.gamebench

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.graphics.Color
import android.graphics.Typeface
import android.os.Build
import android.os.Bundle
import android.util.Log
import android.view.Gravity
import android.view.WindowManager
import android.widget.Button
import android.widget.CheckBox
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import java.util.concurrent.Executors
import org.json.JSONArray
import org.json.JSONObject

/** BENCHMARK-ONLY JNI bridge to `libgame_phone_bench.so`. */
object BenchBridge {
  init {
    System.loadLibrary("game_phone_bench")
  }

  @JvmStatic
  external fun nativeRun(engine: String, seconds: Long, paced: Boolean, parts: String): String
}

class MainActivity : Activity() {
  private val executor = Executors.newSingleThreadExecutor()
  private lateinit var output: TextView
  private lateinit var pacedBox: CheckBox
  private var durationSeconds = 10L
  private var running = false
  private var lastJson = ""

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)

    val dp = resources.displayMetrics.density
    fun px(v: Int) = (v * dp).toInt()

    val root = LinearLayout(this).apply {
      orientation = LinearLayout.VERTICAL
      setBackgroundColor(Color.parseColor("#0F172A"))
      setPadding(px(16), px(48), px(16), px(16))
    }

    val title = TextView(this).apply {
      text = "M0 Game Script Benchmark\n${Build.MODEL} (Android ${Build.VERSION.RELEASE}, API ${Build.VERSION.SDK_INT})"
      setTextColor(Color.WHITE)
      textSize = 18f
      setTypeface(null, Typeface.BOLD)
    }
    root.addView(title)

    val subtitle = TextView(this).apply {
      text = "100 drones + 20 pads/balls (20 events/tick) + HUD + worker thread crossing.\nBenchmark-only (QuickJS is never shipped in production)."
      setTextColor(Color.parseColor("#94A3B8"))
      textSize = 12f
      setPadding(0, px(4), 0, px(12))
    }
    root.addView(subtitle)

    val durationRow = LinearLayout(this).apply {
      orientation = LinearLayout.HORIZONTAL
      gravity = Gravity.CENTER_VERTICAL
    }
    val durButtons = mutableMapOf<Long, Button>()
    fun selectDuration(sec: Long) {
      durationSeconds = sec
      for ((s, b) in durButtons) {
        b.setBackgroundColor(Color.parseColor(if (s == sec) "#2563EB" else "#1E293B"))
      }
    }
    for (sec in listOf(10L, 60L, 600L)) {
      val btn = Button(this).apply {
        text = if (sec == 600L) "10 min" else "${sec}s"
        setTextColor(Color.WHITE)
        setOnClickListener { selectDuration(sec) }
      }
      durButtons[sec] = btn
      durationRow.addView(btn, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply {
        setMargins(px(2), 0, px(2), 0)
      })
    }
    selectDuration(10L)
    root.addView(durationRow)

    pacedBox = CheckBox(this).apply {
      text = "Paced 60 Hz (sleep between frames; use for 10 min thermal test)"
      isChecked = true
      setTextColor(Color.WHITE)
      setPadding(0, px(8), 0, px(8))
    }
    root.addView(pacedBox)

    val runRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
    fun addRunButton(label: String, color: String, engines: List<String>) {
      val btn = Button(this).apply {
        text = label
        setTextColor(Color.WHITE)
        setBackgroundColor(Color.parseColor(color))
        setOnClickListener { startBench(engines) }
      }
      runRow.addView(btn, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply {
        setMargins(px(2), 0, px(2), 0)
      })
    }
    addRunButton("Boa", "#0D9488", listOf("boa"))
    addRunButton("QuickJS", "#7C3AED", listOf("quickjs"))
    addRunButton("Both", "#D97706", listOf("boa", "quickjs"))
    root.addView(runRow)

    val copyBtn = Button(this).apply {
      text = "Copy JSON Report"
      setTextColor(Color.WHITE)
      setBackgroundColor(Color.parseColor("#334155"))
      setOnClickListener {
        if (lastJson.isEmpty()) return@setOnClickListener
        val cm = getSystemService(CLIPBOARD_SERVICE) as ClipboardManager
        cm.setPrimaryClip(ClipData.newPlainText("game_phone_bench.json", lastJson))
        Toast.makeText(this@MainActivity, "Copied JSON to clipboard", Toast.LENGTH_SHORT).show()
      }
    }
    root.addView(copyBtn, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
      setMargins(0, px(6), 0, px(8))
    })

    output = TextView(this).apply {
      text = "Ready. Tap Boa, QuickJS, or Both.\nTip: also watch `adb logcat -s GamePhoneBench`."
      setTextColor(Color.parseColor("#E2E8F0"))
      typeface = Typeface.MONOSPACE
      textSize = 11f
    }
    val scroll = ScrollView(this).apply {
      setBackgroundColor(Color.parseColor("#020617"))
      setPadding(px(10), px(10), px(10), px(10))
      addView(output)
    }
    root.addView(scroll, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f))
    setContentView(root)
  }

  private fun append(line: String) {
    Log.i(TAG, line)
    runOnUiThread { output.append("\n$line") }
  }

  private fun startBench(engines: List<String>) {
    if (running) return
    running = true
    val sec = durationSeconds
    val paced = pacedBox.isChecked
    output.text = "Running ${engines.joinToString(" + ")} for ${sec}s (${if (paced) "paced 60Hz" else "unpaced"}) on ${Build.MODEL}..."
    executor.execute {
      val results = JSONArray()
      val hashes = mutableMapOf<String, String>()
      for (eng in engines) {
        append("\n--- Starting $eng ---")
        val jsonStr = BenchBridge.nativeRun(eng, sec, paced, "")
        try {
          val obj = JSONObject(jsonStr)
          obj.put("device", Build.MODEL)
          obj.put("android", Build.VERSION.RELEASE)
          results.put(obj)
          if (obj.has("error")) {
            append("[$eng] ERROR: ${obj.getString("error")}")
          } else {
            val w = obj.getJSONObject("whole")
            val f = obj.getJSONObject("first_minute")
            val l = obj.getJSONObject("last_minute")
            val c = obj.getJSONObject("crossing_noop")
            val hash = obj.getString("hash")
            hashes[eng] = hash
            append(
              "[$eng] whole p50=${w.getDouble("p50_ms")} p95=${w.getDouble("p95_ms")} p99=${w.getDouble("p99_ms")} " +
                "max=${w.getDouble("max_ms")} ms (>4ms: ${w.getInt("over_4ms")}/${w.getInt("samples")})"
            )
            append("  1st min p50=${f.getDouble("p50_ms")} p99=${f.getDouble("p99_ms")} | last min p50=${l.getDouble("p50_ms")} p99=${l.getDouble("p99_ms")} ms")
            append("  crossing noop p50=${c.getDouble("p50_ms")} p99=${c.getDouble("p99_ms")} ms | ${obj.getInt("bytes_per_frame")} B/frame")
            append("  tick=${obj.getLong("tick")} score=${obj.getDouble("score")} hash=$hash")
          }
        } catch (e: Exception) {
          append("[$eng] parse error: ${e.message}\n$jsonStr")
        }
      }
      if (hashes.size == 2) {
        val vals = hashes.values.toList()
        append("\nDeterminism: ${if (vals[0] == vals[1]) "MATCH" else "MISMATCH"} ($hashes)")
      }
      lastJson = results.toString(2)
      Log.i(TAG, "JSON_REPORT_BEGIN")
      for (chunk in lastJson.chunked(3000)) Log.i(TAG, chunk)
      Log.i(TAG, "JSON_REPORT_END")
      append("\nDone.")
      runOnUiThread { running = false }
    }
  }

  override fun onDestroy() {
    super.onDestroy()
    executor.shutdownNow()
  }

  companion object {
    private const val TAG = "GamePhoneBench"
  }
}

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


package com.google.aetherux.viewfinder

import android.app.Dialog
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Color
import android.os.SystemClock
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.FrameLayout
import androidx.activity.ComponentActivity
import androidx.camera.core.CameraSelector
import androidx.camera.core.ExperimentalGetImage
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.core.UseCase
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.core.content.ContextCompat
import androidx.lifecycle.LifecycleOwner
import com.google.aetherux.adapter.CameraResult
import com.google.aetherux.adapter.ViewfinderModule
import com.google.aetherux.scanner.CameraPermission
import com.google.aetherux.scanner.CurrentActivity
import com.google.mlkit.vision.barcode.BarcodeScannerOptions
import com.google.mlkit.vision.barcode.BarcodeScanning
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.common.InputImage
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * The viewfinder module `DeviceHardware` loads by name ([ViewfinderModule.IMPLEMENTATION]), staged
 * into apps whose screens read barcodes from a `CAMERA_VIEW` (or that ask for it in
 * `aether_app_config.json`): a CameraX preview whose frames ML Kit decodes, plus the full-screen
 * scanner one-shot scans fall back to where Google's code scanner cannot run.
 */
class AetherViewfinderModule : ViewfinderModule {
  override fun createViewfinder(
    context: Context,
    lifecycleOwner: LifecycleOwner,
    front: Boolean,
    onBarcode: ((String, String) -> Unit)?,
  ): View {
    CurrentActivity.track(context)
    return BarcodeViewfinder(context, lifecycleOwner, front, Barcode.FORMAT_ALL_FORMATS, onBarcode)
  }

  override fun releaseViewfinder(view: View) {
    (view as? BarcodeViewfinder)?.release()
  }

  override fun scan(context: Context, front: Boolean, onResult: (CameraResult) -> Unit) {
    CurrentActivity.track(context)
    FallbackScanner.scan(context, front, onResult)
  }
}

/** The scanner for devices the code scanner cannot run on: a full-screen CameraX dialog. */
internal object FallbackScanner {
  fun scan(context: Context, front: Boolean, onResult: (CameraResult) -> Unit) {
    val activity = CurrentActivity.get() as? ComponentActivity
    if (activity == null || activity.isFinishing) {
      onResult(CameraResult.Failure(CameraResult.UNAVAILABLE))
      return
    }
    if (!context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY)) {
      onResult(CameraResult.Failure(CameraResult.UNAVAILABLE))
      return
    }
    CameraPermission.request(context) { granted ->
      if (granted) {
        ScannerDialog(activity, front, onResult).show()
      } else {
        onResult(CameraResult.Failure(CameraResult.PERMISSION_DENIED))
      }
    }
  }
}

/** A full-screen preview that reports the first QR code, or a dismissal. */
private class ScannerDialog(
  activity: ComponentActivity,
  front: Boolean,
  private val onResult: (CameraResult) -> Unit,
) : Dialog(activity, android.R.style.Theme_Black_NoTitleBar_Fullscreen) {
  private var finished = false
  private val viewfinder =
    BarcodeViewfinder(activity, activity, front, Barcode.FORMAT_QR_CODE, repeatMs = 0) { payload, _
      ->
      finish(CameraResult.Success(payload))
    }

  init {
    val root = FrameLayout(activity)
    root.addView(viewfinder, FrameLayout.LayoutParams(MATCH, MATCH))
    val margin = dp(activity, 16)
    val cancel =
      Button(activity).apply {
        text = activity.getString(android.R.string.cancel)
        setOnClickListener { finish(CameraResult.Failure(CameraResult.CANCELLED)) }
      }
    root.addView(
      cancel,
      FrameLayout.LayoutParams(WRAP, WRAP, Gravity.TOP or Gravity.START).apply {
        setMargins(margin, margin, margin, margin)
      },
    )
    setContentView(root)
    // Back and other dismissals are a cancel.
    setOnCancelListener { finish(CameraResult.Failure(CameraResult.CANCELLED)) }
  }

  private fun finish(result: CameraResult) {
    if (finished) return
    finished = true
    viewfinder.release()
    dismiss()
    onResult(result)
  }
}

/**
 * A CameraX preview bound to [lifecycleOwner]. With [onBarcode], ML Kit decodes its frames and
 * reports `(payload, type)` on the main thread, the same payload again only after [repeatMs].
 */
internal class BarcodeViewfinder(
  context: Context,
  private val lifecycleOwner: LifecycleOwner,
  private val front: Boolean,
  formats: Int,
  private val onBarcode: ((String, String) -> Unit)?,
  private val repeatMs: Long = 1500,
) : FrameLayout(context) {
  constructor(
    context: Context,
    lifecycleOwner: LifecycleOwner,
    front: Boolean,
    formats: Int,
    repeatMs: Long,
    onBarcode: (String, String) -> Unit,
  ) : this(context, lifecycleOwner, front, formats, onBarcode, repeatMs)

  private val preview =
    PreviewView(context).apply {
      scaleType = PreviewView.ScaleType.FILL_CENTER
      implementationMode = PreviewView.ImplementationMode.COMPATIBLE
    }
  private val scanner =
    onBarcode?.let {
      BarcodeScanning.getClient(BarcodeScannerOptions.Builder().setBarcodeFormats(formats).build())
    }
  private val analysisExecutor: ExecutorService = Executors.newSingleThreadExecutor()
  private var provider: ProcessCameraProvider? = null
  private var useCases: List<UseCase> = emptyList()
  private var released = false
  private var lastPayload: String? = null
  private var lastAt = 0L

  init {
    setBackgroundColor(Color.BLACK)
    addView(preview, LayoutParams(MATCH, MATCH))
    CameraPermission.request(context) { granted -> if (granted && !released) bind() }
  }

  private fun bind() {
    val future = ProcessCameraProvider.getInstance(context)
    future.addListener(
      {
        if (released) return@addListener
        val cameraProvider =
          try {
            future.get()
          } catch (e: Exception) {
            return@addListener
          }
        provider = cameraProvider
        val cases = mutableListOf<UseCase>()
        cases += Preview.Builder().build().also { it.setSurfaceProvider(preview.surfaceProvider) }
        if (scanner != null) {
          val analysis =
            ImageAnalysis.Builder()
              .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
              .build()
          analysis.setAnalyzer(analysisExecutor) { proxy -> analyze(proxy) }
          cases += analysis
        }
        val selector =
          if (front) CameraSelector.DEFAULT_FRONT_CAMERA else CameraSelector.DEFAULT_BACK_CAMERA
        try {
          cameraProvider.bindToLifecycle(lifecycleOwner, selector, *cases.toTypedArray())
          useCases = cases
        } catch (e: IllegalArgumentException) {
          // No camera with the requested facing: the view stays black, as on the web.
        } catch (e: IllegalStateException) {
          // The lifecycle is already destroyed.
        }
      },
      ContextCompat.getMainExecutor(context),
    )
  }

  @androidx.annotation.OptIn(markerClass = [ExperimentalGetImage::class])
  private fun analyze(proxy: ImageProxy) {
    val image = proxy.image
    val scanner = scanner
    if (image == null || scanner == null || released) {
      proxy.close()
      return
    }
    scanner
      .process(InputImage.fromMediaImage(image, proxy.imageInfo.rotationDegrees))
      .addOnSuccessListener(ContextCompat.getMainExecutor(context)) { codes -> deliver(codes) }
      .addOnCompleteListener { proxy.close() }
  }

  private fun deliver(codes: List<Barcode>) {
    if (released) return
    val code = codes.firstOrNull { !it.rawValue.isNullOrEmpty() } ?: return
    val payload = code.rawValue ?: return
    val now = SystemClock.elapsedRealtime()
    if (payload == lastPayload && now - lastAt < repeatMs) return
    lastPayload = payload
    lastAt = now
    onBarcode?.invoke(payload, typeName(code.format))
  }

  /** Stops the camera and the decoder. Idempotent. */
  fun release() {
    if (released) return
    released = true
    provider?.unbind(*useCases.toTypedArray())
    useCases = emptyList()
    scanner?.close()
    analysisExecutor.shutdown()
  }
}

/** The web runtime's (`BarcodeDetector`) name for an ML Kit barcode format. */
internal fun typeName(format: Int): String =
  when (format) {
    Barcode.FORMAT_QR_CODE -> "qr_code"
    Barcode.FORMAT_EAN_13 -> "ean_13"
    Barcode.FORMAT_EAN_8 -> "ean_8"
    Barcode.FORMAT_CODE_128 -> "code_128"
    Barcode.FORMAT_CODE_39 -> "code_39"
    Barcode.FORMAT_UPC_E -> "upc_e"
    Barcode.FORMAT_UPC_A -> "upc_a"
    Barcode.FORMAT_PDF417 -> "pdf417"
    Barcode.FORMAT_AZTEC -> "aztec"
    Barcode.FORMAT_DATA_MATRIX -> "data_matrix"
    else -> "unknown"
  }

private const val MATCH = ViewGroup.LayoutParams.MATCH_PARENT
private const val WRAP = ViewGroup.LayoutParams.WRAP_CONTENT

private fun dp(context: Context, value: Int): Int =
  TypedValue.applyDimension(
      TypedValue.COMPLEX_UNIT_DIP,
      value.toFloat(),
      context.resources.displayMetrics,
    )
    .toInt()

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

package com.google.aetherux.scanner

import android.Manifest
import android.app.Activity
import android.app.Application
import android.content.Context
import android.content.pm.PackageManager
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.ContextCompat
import com.google.aetherux.adapter.CameraAdapter
import com.google.aetherux.adapter.CameraOptions
import com.google.aetherux.adapter.CameraResult
import com.google.aetherux.adapter.DeviceHardware
import com.google.aetherux.adapter.SystemCameraModule
import com.google.mlkit.common.MlKitException
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import java.lang.ref.WeakReference
import java.util.concurrent.atomic.AtomicInteger

/**
 * The system camera module `DeviceHardware` loads by name ([SystemCameraModule.IMPLEMENTATION]):
 * `scan_qr` opens Google's code scanner (Play services), which needs no camera permission and adds
 * almost nothing to the app. Where it cannot run (no Play services, an old version, its module
 * still downloading) the scan falls back to the viewfinder module's full-screen scanner when the
 * app links it, else reports [CameraResult.UNAVAILABLE].
 */
class AetherScannerModule : SystemCameraModule {
  override fun cameraAdapter(context: Context): CameraAdapter {
    CurrentActivity.track(context)
    return SystemScannerAdapter(context.applicationContext)
  }
}

/** One-shot scans: the code scanner, else the viewfinder module's scanner. */
internal class SystemScannerAdapter(private val appContext: Context) : CameraAdapter {
  override fun scanQrCode(options: CameraOptions, onResult: (String?) -> Unit) {
    scanQrCodeResult(options) { onResult((it as? CameraResult.Success)?.value) }
  }

  override fun capturePhoto(options: CameraOptions, onResult: (String?) -> Unit) {
    onResult(null)
  }

  override fun requestPermission(onResult: (Boolean) -> Unit) {
    CameraPermission.request(appContext, onResult)
  }

  override fun scanQrCodeResult(options: CameraOptions, onResult: (CameraResult) -> Unit) {
    val front = options.facing == "front"
    val scanner =
      GmsBarcodeScanning.getClient(
        appContext,
        GmsBarcodeScannerOptions.Builder().setBarcodeFormats(Barcode.FORMAT_QR_CODE).build(),
      )
    scanner
      .startScan()
      .addOnSuccessListener { barcode ->
        val payload = barcode.rawValue
        onResult(
          if (payload.isNullOrEmpty()) CameraResult.Failure(CameraResult.UNAVAILABLE)
          else CameraResult.Success(payload)
        )
      }
      .addOnCanceledListener { onResult(CameraResult.Failure(CameraResult.CANCELLED)) }
      .addOnFailureListener { e ->
        val denied =
          e is MlKitException &&
            e.errorCode == MlKitException.CODE_SCANNER_CAMERA_PERMISSION_NOT_GRANTED
        if (denied) {
          onResult(CameraResult.Failure(CameraResult.PERMISSION_DENIED))
        } else {
          val viewfinders = DeviceHardware.viewfinderModule
          if (viewfinders != null) {
            viewfinders.scan(appContext, front, onResult)
          } else {
            onResult(CameraResult.Failure(CameraResult.UNAVAILABLE))
          }
        }
      }
  }
}

/** The activity on screen, for permission prompts and the viewfinder module's dialogs. */
object CurrentActivity {
  private var current: WeakReference<Activity>? = null
  private var tracking = false

  fun get(): Activity? = current?.get()

  fun track(context: Context) {
    (context as? Activity)?.let { current = WeakReference(it) }
    if (tracking) return
    val app = context.applicationContext as? Application ?: return
    tracking = true
    app.registerActivityLifecycleCallbacks(
      object : Application.ActivityLifecycleCallbacks {
        override fun onActivityCreated(a: Activity, b: Bundle?) {
          current = WeakReference(a)
        }

        override fun onActivityStarted(a: Activity) {}

        override fun onActivityResumed(a: Activity) {
          current = WeakReference(a)
        }

        override fun onActivityPaused(a: Activity) {}

        override fun onActivityStopped(a: Activity) {}

        override fun onActivitySaveInstanceState(a: Activity, b: Bundle) {}

        override fun onActivityDestroyed(a: Activity) {
          if (current?.get() === a) current = null
        }
      }
    )
  }
}

/** The runtime `CAMERA` permission, asked for through the current activity's result registry. */
object CameraPermission {
  private val requests = AtomicInteger()

  fun granted(context: Context): Boolean =
    ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
      PackageManager.PERMISSION_GRANTED

  /** Answers `true` at once when granted; `false` without an activity to ask from. */
  fun request(context: Context, onResult: (Boolean) -> Unit) {
    if (granted(context)) {
      onResult(true)
      return
    }
    val activity = CurrentActivity.get() as? ComponentActivity
    if (activity == null) {
      onResult(false)
      return
    }
    var launcher: ActivityResultLauncher<String>? = null
    launcher =
      activity.activityResultRegistry.register(
        "aether_camera_permission_${requests.incrementAndGet()}",
        ActivityResultContracts.RequestPermission(),
      ) { ok ->
        launcher?.unregister()
        onResult(ok)
      }
    launcher.launch(Manifest.permission.CAMERA)
  }
}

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

package com.google.aetherux.views.maps

import android.content.Context
import android.content.pm.PackageManager
import android.os.Bundle
import android.view.ViewGroup
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import com.google.aetherux.render.NativeViewPolicy
import com.google.aetherux.render.NativeViews
import com.google.aetherux.render.isRobolectric
import com.google.android.gms.maps.CameraUpdateFactory
import com.google.android.gms.maps.MapView
import com.google.android.gms.maps.model.LatLng
import com.google.android.gms.maps.model.MarkerOptions

private val MAPS_POLICY =
  NativeViewPolicy(
    declaredCapabilities = setOf("network"),
    untrustedAllow = setOf("network"),
    untrustedBlocked = false,
    networkSchemes = setOf("https"),
  )

/** Registers `@aether/maps` (`component: "NativeMapView"`). Called by the generated registry. */
fun registerNativeMapView() {
  NativeViews.register("NativeMapView", policy = MAPS_POLICY) { modifier ->
    if (!hasCapability("network")) {
      Fallback(modifier)
      return@register
    }
    val lat = props.number("latitude") ?: 37.4220
    val lng = props.number("longitude") ?: -122.0841
    val zoom = props.number("zoom")?.toFloat() ?: 14f
    val markerTitle = props.string("markerTitle") ?: props.string("marker_title")

    GoogleMapView(
      latitude = lat,
      longitude = lng,
      zoom = zoom,
      markerTitle = markerTitle,
      modifier = modifier,
    )
  }
}

internal const val PLACEHOLDER_MAPS_API_KEY = "AETHER_DEV_MAPS_API_KEY"

internal fun isConfiguredMapsApiKey(key: String?): Boolean =
  !key.isNullOrBlank() && key != PLACEHOLDER_MAPS_API_KEY && !key.startsWith("\${")

/**
 * Checks whether the host application's manifest declares a real, non-placeholder Google Maps API
 * key under `com.google.android.geo.API_KEY` or `com.google.android.maps.v2.API_KEY`.
 */
internal fun hasGoogleMapsApiKey(context: Context): Boolean {
  return try {
    val appInfo =
      context.packageManager.getApplicationInfo(context.packageName, PackageManager.GET_META_DATA)
    val metaData = appInfo.metaData ?: return false
    val geoKey = metaData.getString("com.google.android.geo.API_KEY")
    val legacyKey = metaData.getString("com.google.android.maps.v2.API_KEY")
    isConfiguredMapsApiKey(geoKey) || isConfiguredMapsApiKey(legacyKey)
  } catch (_: Exception) {
    false
  }
}

/**
 * Native Google Maps view embedded into Jetpack Compose via AndroidView. Intercepts MapView
 * lifecycle events and updates camera/markers reactively. When no Play Services Maps SDK API key is
 * configured, falls back to the keyless Google Maps embed matching `@aether/maps` on Web.
 */
@Composable
fun GoogleMapView(
  latitude: Double,
  longitude: Double,
  modifier: Modifier = Modifier,
  zoom: Float = 14f,
  markerTitle: String? = null,
  isInteractive: Boolean = true,
) {
  val context = LocalContext.current
  val lifecycleOwner = LocalLifecycleOwner.current

  if (isRobolectric) {
    Box(
      modifier =
        modifier
          .fillMaxWidth()
          .height(200.dp)
          .clip(RoundedCornerShape(12.dp))
          .background(Color(0xFFDBEAFE))
          .border(1.dp, Color(0xFF3B82F6), RoundedCornerShape(12.dp))
          .padding(16.dp),
      contentAlignment = Alignment.Center,
    ) {
      Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Text(
          "🗺️ Google Maps Viewport (Headless Test Mode)",
          fontWeight = FontWeight.Bold,
          color = Color(0xFF1E3A8A),
          fontSize = 13.sp,
        )
        Text(
          "Location: $latitude, $longitude (Zoom: $zoom)",
          color = Color(0xFF1D4ED8),
          fontSize = 11.sp,
        )
      }
    }
    return
  }

  if (!hasGoogleMapsApiKey(context)) {
    val zoomInt = zoom.toInt().coerceIn(1, 20)
    val embedHtml =
      remember(latitude, longitude, zoomInt) {
        "<!DOCTYPE html><html><head><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">" +
          "<style>html,body,iframe{margin:0;padding:0;width:100%;height:100%;border:0;display:block;overflow:hidden;}</style>" +
          "</head><body>" +
          "<iframe src=\"https://maps.google.com/maps?q=$latitude,$longitude&amp;z=$zoomInt&amp;output=embed\" allowfullscreen loading=\"eager\"></iframe>" +
          "</body></html>"
      }
    AndroidView(
      factory = { androidCtx ->
        WebView(androidCtx).apply {
          layoutParams =
            ViewGroup.LayoutParams(
              ViewGroup.LayoutParams.MATCH_PARENT,
              ViewGroup.LayoutParams.MATCH_PARENT,
            )
          webViewClient = WebViewClient()
          settings.javaScriptEnabled = true
          settings.domStorageEnabled = true
          tag = embedHtml
          loadDataWithBaseURL("https://maps.google.com/", embedHtml, "text/html", "utf-8", null)
        }
      },
      update = { webView ->
        if (webView.tag != embedHtml) {
          webView.tag = embedHtml
          webView.loadDataWithBaseURL(
            "https://maps.google.com/",
            embedHtml,
            "text/html",
            "utf-8",
            null,
          )
        }
      },
      modifier = modifier.fillMaxWidth().height(220.dp).clip(RoundedCornerShape(12.dp)),
    )
    return
  }

  val mapView = remember { MapView(context) }

  DisposableEffect(lifecycleOwner) {
    val observer = LifecycleEventObserver { _, event ->
      runCatching {
        when (event) {
          Lifecycle.Event.ON_CREATE -> mapView.onCreate(Bundle())
          Lifecycle.Event.ON_START -> mapView.onStart()
          Lifecycle.Event.ON_RESUME -> mapView.onResume()
          Lifecycle.Event.ON_PAUSE -> mapView.onPause()
          Lifecycle.Event.ON_STOP -> mapView.onStop()
          Lifecycle.Event.ON_DESTROY -> mapView.onDestroy()
          else -> {}
        }
      }
    }
    lifecycleOwner.lifecycle.addObserver(observer)
    onDispose {
      lifecycleOwner.lifecycle.removeObserver(observer)
      runCatching { mapView.onDestroy() }
    }
  }

  AndroidView(
    factory = { mapView },
    modifier = modifier.fillMaxWidth().height(220.dp).clip(RoundedCornerShape(12.dp)),
    update = { map ->
      map.getMapAsync { googleMap ->
        googleMap.uiSettings.isZoomControlsEnabled = isInteractive
        googleMap.uiSettings.isScrollGesturesEnabled = isInteractive
        googleMap.uiSettings.isZoomGesturesEnabled = isInteractive

        val target = LatLng(latitude, longitude)
        googleMap.moveCamera(CameraUpdateFactory.newLatLngZoom(target, zoom))
        googleMap.clear()
        val title =
          if (!markerTitle.isNullOrEmpty()) markerTitle else "Location ($latitude, $longitude)"
        googleMap.addMarker(MarkerOptions().position(target).title(title))
      }
    },
  )
}

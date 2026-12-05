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

package com.google.aetherux.reactnative

import com.facebook.react.bridge.Arguments
import com.facebook.react.bridge.ReactContext
import com.facebook.react.bridge.ReadableArray
import com.facebook.react.bridge.WritableMap
import com.facebook.react.module.annotations.ReactModule
import com.facebook.react.uimanager.SimpleViewManager
import com.facebook.react.uimanager.ThemedReactContext
import com.facebook.react.uimanager.UIManagerHelper
import com.facebook.react.uimanager.ViewManagerDelegate
import com.facebook.react.uimanager.annotations.ReactProp
import com.facebook.react.uimanager.events.Event
import com.facebook.react.viewmanagers.AetherHostManagerDelegate
import com.facebook.react.viewmanagers.AetherHostManagerInterface
import org.json.JSONObject

/** Fabric view manager for `<AetherHost>`: maps props and events onto [AetherReactView]. */
@ReactModule(name = AetherHostManager.NAME)
class AetherHostManager :
  SimpleViewManager<AetherReactView>(), AetherHostManagerInterface<AetherReactView> {

  private val delegate = AetherHostManagerDelegate(this)

  override fun getDelegate(): ViewManagerDelegate<AetherReactView> = delegate

  override fun getName(): String = NAME

  override fun createViewInstance(context: ThemedReactContext): AetherReactView {
    val view = AetherReactView(context)
    view.listener =
      object : AetherReactView.Listener {
        override fun onStateChange(key: String, value: String) {
          emit(view, "topStateChange") {
            putString("key", key)
            putString("value", value)
          }
        }

        override fun onHostCall(name: String, args: Map<String, String>) {
          emit(view, "topHostCall") {
            putString("name", name)
            putString("args", JSONObject(args).toString())
          }
        }

        override fun onNavigate(url: String, replace: Boolean) {
          emit(view, "topNavigate") {
            putString("url", url)
            putBoolean("replace", replace)
          }
        }

        override fun onLoadError(message: String) {
          emit(view, "topLoadError") { putString("message", message) }
        }
      }
    return view
  }

  override fun onDropViewInstance(view: AetherReactView) {
    view.close()
    super.onDropViewInstance(view)
  }

  @ReactProp(name = "source")
  override fun setSource(view: AetherReactView, value: String?) {
    view.setSource(value.orEmpty())
  }

  @ReactProp(name = "trust")
  override fun setTrust(view: AetherReactView, value: String?) {
    view.setTrusted(value == "trusted")
  }

  @ReactProp(name = "stateJson")
  override fun setStateJson(view: AetherReactView, value: String?) {
    view.setStateJson(value ?: "{}")
  }

  @ReactProp(name = "watchKeys")
  override fun setWatchKeys(view: AetherReactView, value: ReadableArray?) {
    view.setWatchKeys(value.toStringList())
  }

  @ReactProp(name = "hostFunctions")
  override fun setHostFunctions(view: AetherReactView, value: ReadableArray?) {
    view.setHostFunctions(value.toStringList())
  }

  @ReactProp(name = "interceptNavigation")
  override fun setInterceptNavigation(view: AetherReactView, value: Boolean) {
    view.setInterceptNavigation(value)
  }

  override fun getExportedCustomDirectEventTypeConstants(): Map<String, Any> =
    mapOf(
      "topStateChange" to mapOf("registrationName" to "onStateChange"),
      "topHostCall" to mapOf("registrationName" to "onHostCall"),
      "topNavigate" to mapOf("registrationName" to "onNavigate"),
      "topLoadError" to mapOf("registrationName" to "onLoadError"),
    )

  private fun emit(view: AetherReactView, name: String, fill: WritableMap.() -> Unit) {
    val context = view.context as? ReactContext ?: return
    val dispatcher = UIManagerHelper.getEventDispatcherForReactTag(context, view.id) ?: return
    val data = Arguments.createMap().apply(fill)
    dispatcher.dispatchEvent(AetherEvent(UIManagerHelper.getSurfaceId(view), view.id, name, data))
  }

  private class AetherEvent(
    surfaceId: Int,
    viewTag: Int,
    private val name: String,
    private val data: WritableMap,
  ) : Event<AetherEvent>(surfaceId, viewTag) {
    override fun getEventName(): String = name

    override fun getEventData(): WritableMap = data
  }

  companion object {
    const val NAME = "AetherHost"

    private fun ReadableArray?.toStringList(): List<String> {
      if (this == null) return emptyList()
      return (0 until size()).mapNotNull { getString(it) }
    }
  }
}

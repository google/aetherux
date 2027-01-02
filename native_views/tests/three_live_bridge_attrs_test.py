# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

"""`@aether/three-live` on the web forwards every element attribute it offers.

The web view is three files that must agree: the manifest
(`aether_native_view.json`) declares the props, the SSR template (`web.html`)
renders each as an attribute of the `<ae-three-live>` placeholder, and the
bridge (`three_live_view.js`) strips unset ones and maps each reactive prop's
lowercased name (`sectiongizmo`) to the element attribute (`section-gizmo`).
`<three-live>`'s own observed attributes are listed here too, so a new one is
either forwarded or excluded on purpose.
"""

import json
import os
import re
import unittest

_PKG = os.path.join(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "three-live"
)

# `ThreeLiveElement.observedAttributes` of the Three-Live engine this package
# targets (`three-live/src/three-live-element.ts`).
_ELEMENT_OBSERVED = (
    "src ios-src script-src sandbox capabilities allow-client-scripts poster"
    " camera-controls camera-orbit camera-target min-camera-orbit"
    " max-camera-orbit field-of-view camera-fit-fill selected-meshes ar ar-modes"
    " ar-scale ar-placement exposure exposure-min exposure-max exposure-speed"
    " shadow-intensity shadow-softness"
    " tone-mapping bloom bloom-threshold bloom-radius outline outline-selected"
    " outline-color environment-image skybox-image autoplay animation-name"
    " variant-name auto-rotate auto-rotate-delay rotation-per-second renderer"
    " shadow-maps section-plane section-gizmo section-cap section-cap-color"
    " cutaway time-of-day mood sun-azimuth daylight-lamps sky sky-clouds"
    " ibl-neutrality solar-latitude solar-longitude solar-date solar-tz"
    " north-yaw fog shadow-map-size max-local-shadow-lights"
    " max-active-local-lights quality"
).split()

# Element attributes the view sets itself rather than forwarding a prop.
_OWNED_BY_THE_VIEW = {
    # Granted from the route's trust and `data-ae-capabilities` (bootOne).
    "capabilities": "the capability gate",
    # Set only when the `scripts` capability is granted and `code` is present.
    "allow-client-scripts": "the capability gate",
}


def _read(*parts):
  with open(os.path.join(_PKG, *parts), encoding="utf-8") as f:
    return f.read()


def _js_list(js, name):
  body = re.search(r"const %s = \[(.*?)\];" % name, js, re.S).group(1)
  return set(re.findall(r"'([^']+)'", body))


def _js_map(js, name):
  body = re.search(r"const %s = \{(.*?)\};" % name, js, re.S).group(1)
  return dict(re.findall(r"^\s*'?([\w-]+)'?:\s*'([^']+)'", body, re.M))


class ThreeLiveBridgeTest(unittest.TestCase):

  @classmethod
  def setUpClass(cls):
    super().setUpClass()
    cls.manifest = json.loads(_read("aether_native_view.json"))
    cls.template = _read("web", "web.html")
    cls.js = _read("web", "three_live_view.js")
    cls.template_attrs = dict(
        re.findall(r'\s([\w-]+)="\$\{(\w+)(?:\|\|[^}]*)?\}"', cls.template)
    )
    cls.reactive = _js_map(cls.js, "REACTIVE_ATTRS")
    cls.optional = _js_list(cls.js, "OPTIONAL_ATTRS")

  def test_every_element_attribute_is_forwarded_or_owned_by_the_view(self):
    missing = [
        a
        for a in _ELEMENT_OBSERVED
        if a not in self.template_attrs and a not in _OWNED_BY_THE_VIEW
    ]
    self.assertEqual(missing, [], "web.html renders no attribute for these")

  def test_newer_attributes_are_web_props_that_update_live(self):
    props = self.manifest["props"]
    for prop, attr, values in [
        ("sectionGizmo", "section-gizmo", ["auto", "always", "none"]),
        ("sectionCap", "section-cap", ["none", "solid"]),
        ("sectionCapColor", "section-cap-color", None),
        ("cameraFitFill", "camera-fit-fill", None),
        ("cutaway", "cutaway", ["auto", "off"]),
        ("shadowMaps", "shadow-maps", ["auto", "pcf", "off"]),
        ("renderer", "renderer", ["auto", "webgpu", "webgl2"]),
        ("autoRotateDelay", "auto-rotate-delay", None),
        ("rotationPerSecond", "rotation-per-second", None),
        ("selectedMeshes", "selected-meshes", None),
        (
            "toneMapping",
            "tone-mapping",
            ["neutral", "aces", "agx", "reinhard", "none"],
        ),
    ]:
      with self.subTest(prop=prop):
        spec = props[prop]
        self.assertTrue(spec.get("reactive"), spec)
        if values:
          self.assertEqual(spec.get("values"), values)
        self.assertEqual(self.template_attrs.get(attr), prop)
        self.assertEqual(self.reactive.get(prop.lower()), attr)

  def test_a_binding_back_at_the_engine_default_drops_the_attribute(self):
    # The runtime never writes an empty value back, so "auto" (which the
    # engine reads as no attribute) must remove the attribute.
    off = _js_map(self.js, "OFF_VALUES")
    for attr, default in [
        ("section-gizmo", "auto"),
        ("section-cap", "none"),
        ("camera-fit-fill", "auto"),
        ("cutaway", "auto"),
        ("shadow-maps", "auto"),
        ("renderer", "auto"),
    ]:
      with self.subTest(attr=attr):
        self.assertEqual(off.get(attr), default)

  def test_reactive_props_reach_their_attribute(self):
    for prop, spec in self.manifest["props"].items():
      if not spec.get("reactive") or "web" not in spec.get(
          "platforms", ["web"]
      ):
        continue
      if prop == "detections":
        continue  # Re-applied by its own observer (wireDetections).
      with self.subTest(prop=prop):
        attr = self.reactive.get(prop.lower())
        self.assertIsNotNone(attr, "no REACTIVE_ATTRS entry")
        self.assertIn(
            attr, self.template_attrs, "web.html renders no %s" % attr
        )

  def test_unset_props_with_no_default_are_stripped(self):
    # An attribute rendered as "" when its prop is unset must be removed, so
    # the element keeps its own default instead of parsing "".
    stripped = (
        self.optional
        | _js_list(self.js, "BOOL_ATTRS")
        | set(_js_map(self.js, "OFF_VALUES"))
    )
    for attr in re.findall(r'\s([\w-]+)="\$\{\w+\|\|\}"', self.template):
      if attr in ("class",) or attr.startswith("ae-on-"):
        continue
      with self.subTest(attr=attr):
        self.assertIn(attr, stripped)

  def test_autoplay_defaults_to_false(self):
    self.assertIs(self.manifest["props"]["autoplay"]["default"], False)
    self.assertIn('autoplay="${autoplay||false}"', self.template)

  def test_studio_props_and_events(self):
    props = self.manifest["props"]
    bools = _js_list(self.js, "BOOL_ATTRS")
    off = _js_map(self.js, "OFF_VALUES")
    self.assertNotIn("hover-ring", bools)
    self.assertEqual(off.get("hover-ring"), "true")
    self.assertEqual(off.get("sky"), "auto")
    self.assertEqual(off.get("collision"), "auto")
    self.assertEqual(off.get("layers-ui"), "false")
    self.assertEqual(off.get("quality"), "auto")
    self.assertEqual(off.get("ambient-occlusion"), "off")
    self.assertEqual(off.get("ambient-occlusion-quality"), "auto")
    self.assertEqual(off.get("procedural-textures"), "embed")
    expected_props = [
        ("timeOfDay", "time-of-day"),
        ("mood", "mood"),
        ("sunAzimuth", "sun-azimuth"),
        ("daylightLamps", "daylight-lamps"),
        ("sky", "sky"),
        ("skyClouds", "sky-clouds"),
        ("iblNeutrality", "ibl-neutrality"),
        ("solarLatitude", "solar-latitude"),
        ("solarLongitude", "solar-longitude"),
        ("solarDate", "solar-date"),
        ("solarTz", "solar-tz"),
        ("northYaw", "north-yaw"),
        ("fog", "fog"),
        ("navigation", "navigation"),
        ("walkFov", "walk-fov"),
        ("dragLook", "drag-look"),
        ("hoverRing", "hover-ring"),
        ("collision", "collision"),
        ("collisionMaxMeshTris", "collision-max-mesh-tris"),
        ("interactDistance", "interact-distance"),
        ("autoOpenDoors", "auto-open-doors"),
        ("bookmarksUi", "bookmarks-ui"),
        ("bookmarkName", "data-bookmark-name"),
        ("cameraResetKey", "data-camera-reset-key"),
        ("layersUi", "layers-ui"),
        ("hiddenLayers", "hidden-layers"),
        ("soloLayer", "solo-layer"),
        ("quality", "quality"),
        ("ambientOcclusion", "ambient-occlusion"),
        ("ambientOcclusionIntensity", "ambient-occlusion-intensity"),
        ("ambientOcclusionRadius", "ambient-occlusion-radius"),
        ("ambientOcclusionQuality", "ambient-occlusion-quality"),
        ("shadowMapSize", "shadow-map-size"),
        ("maxActiveLocalLights", "max-active-local-lights"),
        ("maxLocalShadowLights", "max-local-shadow-lights"),
        ("proceduralTextures", "procedural-textures"),
        ("editPayload", "data-edit-payload"),
        ("editRevision", "data-edit-revision"),
    ]
    self.assertEqual(len(expected_props), 38)
    for prop, attr in expected_props:
      with self.subTest(prop=prop):
        self.assertTrue(props[prop].get("reactive"), props[prop])
        self.assertEqual(self.template_attrs.get(attr), prop)
        self.assertEqual(self.reactive.get(prop.lower()), attr)
    events = self.manifest["events"]
    for ev, attr in [
        ("onSceneLoaded", "ae-on-scene-loaded"),
        ("onError", "ae-on-error"),
        ("onNavigationChange", "ae-on-navigation-change"),
        ("onBookmarkChange", "ae-on-bookmark-change"),
        ("onLayersChange", "ae-on-layers-change"),
        ("onEditResult", "ae-on-edit-result"),
    ]:
      with self.subTest(event=ev):
        self.assertIn(ev, events)
        self.assertEqual(self.template_attrs.get(attr), ev)
    for coord in ("hitX", "hitY", "hitZ"):
      self.assertEqual(events["onMeshClick"].get(coord), "number")

  def test_template_props_are_declared(self):
    props = set(self.manifest["props"]) | set(self.manifest.get("events", {}))
    for attr, prop in self.template_attrs.items():
      # `capabilities` is the framework's per-view grant, not a package prop.
      if prop in ("id", "class", "fallback", "capabilities"):
        continue
      with self.subTest(attr=attr):
        self.assertIn(prop, props)

  def test_meshopt_vendor_and_wasm_csp_declared(self):
    web = self.manifest["web"]
    self.assertIn("three-live-meshopt.min.js", web["vendor"])
    self.assertIn("'wasm-unsafe-eval'", web["csp"]["script-src"])
    self.assertNotIn("'unsafe-eval'", web["csp"]["script-src"])

  def test_webgpu_full_bundle_vendor_and_opt_in_loader(self):
    web = self.manifest["web"]
    self.assertIn("three-live-full-webgpu.min.js", web["vendor"])
    self.assertNotIn("default", self.manifest["props"]["renderer"])
    with open(
        os.path.join(_PKG, "web", "three_live_view.js"), encoding="utf-8"
    ) as f:
      bridge = f.read()
    self.assertIn("three-live-full-webgpu.min.js", bridge)
    self.assertIn("navigator.gpu", bridge)

  def test_ar_exposure_and_auto_rotate_are_reactive_and_native_postprocess_wired(
      self,
  ):
    props = self.manifest["props"]
    for prop, attr in [
        ("ar", "ar"),
        ("exposure", "exposure"),
        ("exposureMin", "exposure-min"),
        ("exposureMax", "exposure-max"),
        ("exposureSpeed", "exposure-speed"),
        ("autoRotate", "auto-rotate"),
    ]:
      with self.subTest(prop=prop):
        self.assertTrue(props[prop].get("reactive"), props[prop])
        self.assertEqual(self.template_attrs.get(attr), prop)
        self.assertEqual(self.reactive.get(prop.lower()), attr)
    self.assertEqual(props["exposure"].get("type"), "string")

    kt = _read("android", "ThreeLiveView.kt")
    self.assertIn("parseBloomAttr", kt)
    self.assertIn("cfg.bloomStrength", kt)
    self.assertIn('"setExposure"', kt)
    self.assertIn('"setAutoExposure"', kt)
    self.assertIn("Double::class.javaObjectType", kt)
    self.assertIn('"stepAdaptiveExposure"', kt)
    self.assertIn('"setFixedExposure"', kt)
    self.assertIn('"applyDaylight"', kt)
    self.assertIn("cameraWorld.size >= 16", kt)

    swift = _read("ios", "ThreeLiveView.swift")
    self.assertIn("parseBloomAttr", swift)
    self.assertIn("enablePostProcessing", swift)
    self.assertIn("applyPostProcessing", swift)
    self.assertIn("wt.getBookmarks().isEmpty", swift)
    self.assertIn("live.setAutoExposure(", swift)
    self.assertIn("live.stepAdaptiveExposure(", swift)
    self.assertIn("setFixedExposure(", swift)
    self.assertIn("lastAutoSkyProbeTime", swift)

  def test_measure_clear_outline_and_android_reset_camera_parity(self):
    props = self.manifest["props"]
    spec = props["measureClearRevision"]
    self.assertTrue(spec.get("reactive"), spec)
    self.assertEqual(
        self.template_attrs.get("data-measure-clear-revision"),
        "measureClearRevision",
    )
    self.assertEqual(
        self.reactive.get("measureclearrevision"),
        "data-measure-clear-revision",
    )
    self.assertIn("clearMeasurements", self.js)
    self.assertNotIn("dispatchViewEvent", self.js)

    kt = _read("android", "ThreeLiveView.kt")
    self.assertIn("measureClearRevision", kt)
    self.assertIn("f.clearMeasurements()", kt)
    self.assertIn('"resetCamera"', kt)
    self.assertIn('"auto auto auto"', kt)
    self.assertIn('"setSelectedNodes"', kt)
    self.assertIn('"setOutlineOptions"', kt)
    self.assertIn("applySelectionAndOutline", kt)

    swift = _read("ios", "ThreeLiveView.swift")
    self.assertIn("measureClearRevision", swift)
    self.assertIn("features.clearMeasurements()", swift)
    self.assertIn("applySelectionAndOutline", swift)
    self.assertIn("RealityKitHelper.applyOutline", swift)

  def test_camera_framing_props_and_hit_normals(self):
    props = self.manifest["props"]
    for prop, attr in [
        ("fieldOfView", "field-of-view"),
        ("minFieldOfView", "min-field-of-view"),
        ("maxFieldOfView", "max-field-of-view"),
        ("cameraLensShift", "camera-lens-shift"),
        ("cameraAction", "data-camera-action"),
        ("hiddenMeshes", "data-hidden-meshes"),
        ("cutaway", "cutaway"),
    ]:
      with self.subTest(prop=prop):
        self.assertTrue(props[prop].get("reactive"), props[prop])
        self.assertNotIn("platforms", props[prop], props[prop])
        self.assertEqual(self.template_attrs.get(attr), prop)
        self.assertEqual(self.reactive.get(prop.lower()), attr)

    ev = self.manifest["events"]["onMeshClick"]
    for coord in ("hitNX", "hitNY", "hitNZ"):
      self.assertEqual(ev.get(coord), "number")
    self.assertEqual(
        self.manifest["events"]["onPhotoCaptured"].get("walkPoseJson"), "string"
    )
    self.assertEqual(
        self.manifest["events"]["onBookmarkChange"].get("lensShift"), "number"
    )

    self.assertIn("applyCameraAction", self.js)
    self.assertIn("applyHiddenMeshes", self.js)
    self.assertIn("entry.visible = false", self.js)
    self.assertIn("layersController.refresh", self.js)
    self.assertIn("walkPoseJson", self.js)
    self.assertIn("hitNX:", self.js)

    kt = _read("android", "ThreeLiveView.kt")
    for needle in (
        "cameraLensShift",
        "cameraAction",
        "hiddenMeshes",
        "minFieldOfView",
        "maxFieldOfView",
        "cutawayEnabled",
        "applyHiddenMeshes",
        "applyCameraAction",
        '"setCameraLensShift"',
        '"hitNX"',
    ):
      self.assertIn(needle, kt)

    swift = _read("ios", "ThreeLiveView.swift")
    for needle in (
        "cameraLensShift",
        "cameraAction",
        "hiddenMeshes",
        "minFieldOfView",
        "maxFieldOfView",
        "cutawayEnabled",
        "applyLensShift",
        "applyHiddenMeshes",
        "applyCameraAction",
        "ProjectiveTransformCameraComponent",
        '"hitNX"',
    ):
      self.assertIn(needle, swift)

  def test_ios_touches_pass_through_pointer_events_none(self):
    swift = _read("ios", "ThreeLiveView.swift")
    # Every touch goes through the one filtered hit test.
    self.assertEqual(swift.count("arView.hitTest("), 1)
    self.assertNotIn("query: .nearest", swift)
    self.assertEqual(swift.count("pointerEventsNone != true"), 2)
    self.assertGreaterEqual(swift.count("pointerHit(at: point, in: arView)"), 3)

  def test_ios_load_scene_pins_loaded_key_on_error(self):
    swift = _read("ios", "ThreeLiveView.swift")
    start = swift.index("private func loadSceneIfNeeded(")
    end = swift.index("coordinator.installScene(", start)
    body = swift[start:end]
    cancel_idx = body.index("guard !Task.isCancelled else")
    fail_idx = body.index("guard let loadedEntity = entity else")
    fail_block = body[fail_idx:]
    self.assertIn("coordinator.events.sceneError(", fail_block)
    self.assertNotIn(
        "loadedKey = nil",
        fail_block,
        "iOS loadSceneIfNeeded must keep loadedKey pinned after failure so "
        "onError state updates do not re-trigger the failing compile/fetch",
    )
    cancel_block = body[cancel_idx:fail_idx]
    self.assertIn(
        "if coordinator.loadedKey == key { coordinator.loadedKey = nil }",
        cancel_block,
    )

  def test_on_scene_loaded_three_live_json_and_ios_resolved_camera_options(
      self,
  ):
    on_loaded = self.manifest["events"]["onSceneLoaded"]
    self.assertEqual(on_loaded.get("threeLiveJson"), "string")
    dts = _read("index.d.ts")
    self.assertIn("threeLiveJson?: string;", dts)

    for rel, key_needle in (
        (("web", "three_live_view.js"), "extras.threeLive"),
        (("android", "ThreeLiveView.kt"), '"threeLive"'),
        (("ios", "ThreeLiveView.swift"), '"threeLive"'),
    ):
      src = _read(*rel)
      with self.subTest(file="/".join(rel)):
        self.assertIn("threeLiveJson", src)
        self.assertIn(key_needle, src)
        self.assertIn('"cameraOptions"', src.replace("'", '"'))
        self.assertIn('"viewer"', src.replace("'", '"'))

    swift = _read("ios", "ThreeLiveView.swift")
    self.assertIn("session.resolvedCameraOptions(host:", swift)
    self.assertIn("orbit.apply(resolvedCameraOptions(for: live))", swift)
    self.assertGreaterEqual(
        swift.count("coordinator.orbit.apply(coordinator.resolvedCameraOptions())"),
        2,
    )

  def test_reactive_shadow_orbit_props_contact_shadows_and_host_functions(self):
    props = self.manifest["props"]
    for prop, attr in (
        ("cameraControls", "camera-controls"),
        ("minCameraOrbit", "min-camera-orbit"),
        ("maxCameraOrbit", "max-camera-orbit"),
        ("shadowIntensity", "shadow-intensity"),
        ("shadowSoftness", "shadow-softness"),
        ("screenSpaceContactShadows", "screen-space-contact-shadows"),
        (
            "screenSpaceContactShadowDistance",
            "screen-space-contact-shadow-distance",
        ),
        (
            "screenSpaceContactShadowIntensity",
            "screen-space-contact-shadow-intensity",
        ),
        ("roboticsUi", "robotics-ui"),
        ("roboticsReplayUi", "robotics-replay-ui"),
        ("roboticsFrames", "robotics-frames"),
        ("roboticsRecording", "robotics-recording"),
        ("autoplay", "autoplay"),
    ):
      with self.subTest(prop=prop):
        self.assertTrue(props[prop].get("reactive"), props[prop])
        self.assertEqual(self.template_attrs.get(attr), prop)
        self.assertEqual(self.reactive.get(prop.lower()), attr)

    self.assertEqual(
        self.manifest["events"]["onPhotoCaptured"].get("blobId"), "string"
    )
    self.assertEqual(
        self.manifest["events"]["onAnimationTick"],
        {
            "activeIndex": "integer",
            "activeName": "string",
            "currentTimeSec": "number",
            "durationSec": "number",
            "playing": "boolean",
            "speed": "number",
            "looping": "boolean",
        },
    )
    self.assertIn('ae-on-animation-tick="${onAnimationTick||}"', self.template)
    host_fns = self.manifest.get("host_functions", {})
    self.assertEqual(
        sorted(host_fns.keys()),
        [
            "threeLive.activateAR",
            "threeLive.animation",
            "threeLive.capturePhoto",
            "threeLive.decodeSceneLink",
            "threeLive.encodeSceneLink",
            "threeLive.exportModel",
            "threeLive.getBounds",
            "threeLive.readCamera",
            "threeLive.robotics",
        ],
    )
    for fn_id, spec in host_fns.items():
      with self.subTest(fn_id=fn_id):
        self.assertFalse(spec.get("allowUntrusted", False))


if __name__ == "__main__":
  unittest.main()

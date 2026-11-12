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

@file:Suppress("WildcardImport", "PackageName", "UNUSED_PARAMETER", "UNUSED_VARIABLE")

package com.google.aetherux.dsl

import com.google.aetherux.protocol.*

// Icons and native views (`ThreeLive`, `Lottie`).

/** Which variant of an icon's glyph is drawn (`UINode.icon_fill`). */
enum class IconFill {
  /** The platform's default glyph. */
  Unspecified,
  Outline,
  Filled,
}

/**
 * A Compose-style icon reference, `Icons.<Style>.<Name>`. The compiler reads the reference as
 * written and resolves the name through Aether's shared icon table (core/styles/icons.json:
 * `ArrowBack` is the semantic icon `back`); nothing here enumerates icons.
 */
class ImageVector(val name: String, val fill: IconFill = IconFill.Unspecified)

/**
 * The namespaces of Compose's `Icons.<Style>.<Name>`. `Filled`/`Default` draw the platform's
 * default glyph and `Outlined` the outline one; `Rounded`, `Sharp` and `TwoTone` are corner styles,
 * which Aether sets app-wide with the `icon-style.family` design token (the compiler warns).
 */
@Suppress("ClassName")
object Icons {
  object Filled

  object Default

  object Outlined

  object Rounded

  object Sharp

  object TwoTone

  object AutoMirrored {
    object Filled

    object Outlined

    object Rounded

    object Sharp

    object TwoTone
  }
}

open class IconNode(
  val name: Any = "",
  val contentDescription: String? = null,
  val tint: Color? = null,
  val fill: IconFill = IconFill.Unspecified,
  modifier: Modifier = Modifier(),
) : AetherNode("Icon") {
  init {
    applyModifier(modifier)
    when (name) {
      is AetherExpression -> stateBindings["name"] = name
      is ImageVector -> attributes["name"] = name.name
      else -> attributes["name"] = name.toString()
    }
    if (contentDescription != null) {
      attributes["a11yLabel"] = contentDescription
    } else {
      attributes["a11yHidden"] = "true"
    }
    if (tint != null) styleProperties["color"] = tint.toString()
    val effectiveFill =
      if (fill != IconFill.Unspecified) fill else (name as? ImageVector)?.fill ?: fill
    if (effectiveFill != IconFill.Unspecified) attributes["fill"] = effectiveFill.name.lowercase()
  }
}

/**
 * An Aether icon, as JSX's `<Icon>`: [name] is an Aether semantic icon name (`"back"`, `"share"`;
 * see core/styles/icons.json), a bound name, or a Compose `Icons.<Style>.<Name>` reference, which
 * the compiler maps to its semantic name. [contentDescription] labels it for accessibility (`null`
 * or omitted: decorative, hidden), `Modifier.size(n.dp)` sizes it (14/16/20/24/32 are the named
 * icon sizes), [tint] colours it and [fill] picks the outline or filled glyph. The positional order
 * is Compose's `Icon(imageVector, contentDescription, modifier, tint)`.
 */
@Composable
fun Icon(
  name: Any,
  contentDescription: String? = null,
  modifier: Modifier = Modifier,
  tint: Color? = null,
  fill: IconFill = IconFill.Unspecified,
): IconNode = IconNode(name, contentDescription, tint, fill, modifier)

/**
 * A compact label (Material's assist/filter chip), built the way the compiler lowers it: a text
 * with the classes `ae-chip`, `ae-chip-<variant>` and `ae-chip-<size>`, or a button with the same
 * classes when [onClick] is given. [selected] (a boolean or a bound state) marks a pressable chip
 * pressed and a plain chip selected, which draws the `.ae-chip:selected` style.
 */
@Composable
fun Chip(
  text: Any,
  modifier: Modifier = Modifier,
  variant: ComponentVariant = ComponentVariant.Unspecified,
  size: ComponentSize = ComponentSize.Unspecified,
  onClick: AetherAction? = null,
  selected: Any? = null,
): AetherNode {
  val classes = buildList {
    add("ae-chip")
    if (variant != ComponentVariant.Unspecified) add("ae-chip-${variant.name.lowercase()}")
    when (size) {
      ComponentSize.ExtraSmall -> "xs"
      ComponentSize.Small -> "sm"
      ComponentSize.Medium -> "md"
      ComponentSize.Large -> "lg"
      ComponentSize.ExtraLarge -> "xl"
      ComponentSize.Unspecified -> null
    }?.let { add("ae-chip-$it") }
  }
  val mod = modifier.className(classes.joinToString(" "))
  fun AetherNode.withSelected(vararg keys: String): AetherNode {
    for (key in keys) {
      when (selected) {
        null -> {}
        is AetherExpression -> stateBindings[key] = selected
        else -> attributes[key] = selected.toString()
      }
    }
    return this
  }
  if (onClick == null) return TextNode(text, mod).withSelected("aria-selected")
  val button = ButtonNode(variant = variant, size = size, onClick = onClick, modifier = mod)
  button.addChild(TextNode(text))
  return button.withSelected("selected", "aria-pressed")
}

@Composable
fun Card(modifier: Modifier = Modifier, content: BoxScope.() -> Unit = {}): BoxNode =
  Box(modifier.className("card"), content = content)

@Composable
fun Avatar(
  src: Any,
  alt: String = "",
  size: DpValue = 40.dp,
  modifier: Modifier = Modifier,
): ImageNode =
  Image(src, alt, size, size, modifier.borderRadius((size.value.toInt() / 2).dp).clipToBounds())

@Composable
fun LazyColumn(
  modifier: Modifier = Modifier,
  verticalArrangement: Arrangement = Arrangement.Top,
  horizontalAlignment: Alignment = Alignment.Start,
  filterQuery: String = "",
  filterFields: List<String> = emptyList(),
  content: LazyListScope.() -> Unit = {},
): LazyListNode {
  val node =
    LazyListNode(
      isHorizontal = false,
      modifier = modifier,
      filterQuery = filterQuery,
      filterFields = filterFields,
    )
  node.content()
  return node
}

@Composable
fun LazyRow(
  modifier: Modifier = Modifier,
  horizontalArrangement: Arrangement = Arrangement.Start,
  verticalAlignment: Alignment = Alignment.Top,
  filterQuery: String = "",
  filterFields: List<String> = emptyList(),
  content: LazyListScope.() -> Unit = {},
): LazyListNode {
  val node =
    LazyListNode(
      isHorizontal = true,
      modifier = modifier,
      filterQuery = filterQuery,
      filterFields = filterFields,
    )
  node.content()
  return node
}

@Composable
fun Suspense(modifier: Modifier = Modifier, content: SuspenseNode.() -> Unit = {}): SuspenseNode {
  val node = SuspenseNode(modifier)
  node.content()
  return node
}

@Composable
fun ErrorBoundary(
  modifier: Modifier = Modifier,
  content: ErrorBoundaryNode.() -> Unit = {},
): ErrorBoundaryNode {
  val node = ErrorBoundaryNode(modifier)
  node.content()
  return node
}

@Composable
fun CameraView(
  facing: String = "back",
  modifier: Modifier = Modifier,
  content: CameraViewNode.() -> Unit = {},
): CameraViewNode {
  val node = CameraViewNode(facing, modifier)
  node.content()
  return node
}

@Composable
fun NativeView(
  viewType: String,
  modifier: Modifier = Modifier,
  content: NativeViewNode.() -> Unit = {},
): NativeViewNode {
  val node = NativeViewNode(viewType, modifier)
  node.content()
  return node
}

@Composable
fun SubtreeTemplate(
  templateId: String,
  modifier: Modifier = Modifier,
  content: SubtreeTemplateNode.() -> Unit = {},
): SubtreeTemplateNode {
  val node = SubtreeTemplateNode(templateId, modifier)
  node.content()
  return node
}

open class ThreeLiveNode(
  val src: String = "",
  val sceneSrc: String = "",
  val iosSrc: String = "",
  val scriptSrc: String = "",
  val code: String = "",
  val sandbox: String = "",
  val poster: String = "",
  val scale: String = "",
  val cameraControls: String = "",
  val cameraOrbit: String = "",
  val camera: String = "",
  val cameraTarget: String = "",
  val minCameraOrbit: String = "",
  val maxCameraOrbit: String = "",
  val fieldOfView: String = "",
  val selectedMesh: String = "",
  val ar: String = "",
  val arModes: String = "",
  val arScale: String = "",
  val arPlacement: String = "",
  val exposure: String = "",
  val environmentIntensity: String = "",
  val environmentImage: String = "",
  val skyboxImage: String = "",
  val shadowIntensity: String = "",
  val shadowSoftness: String = "",
  val toneMapping: String = "",
  val bloom: String = "",
  val bloomThreshold: String = "",
  val bloomRadius: String = "",
  val outline: String = "",
  val outlineSelected: String = "",
  val outlineColor: String = "",
  val autoplay: String = "",
  val animationName: String = "",
  val variantName: String = "",
  val autoRotate: String = "",
  val plugins: String = "",
  val xrMode: String = "",
  val xrDepth: String = "",
  val xrHands: String = "",
  val xrSimulator: String = "",
  val xrProfile: String = "",
  val soundFeedback: String = "",
  val xrBlocks: String = "",
  val worldUnderstanding: String = "",
  val spatialPaint: String = "",
  val allowRemoteSplats: String = "",
  val geminiLiveUrl: String = "",
  val geminiLiveSetup: String = "",
  val sharedRoom: String = "",
  val peerName: String = "",
  val peerColor: String = "",
  val sharedRoomVoice: String = "",
  modifier: Modifier = Modifier(),
) : AetherNode("ThreeLive") {
  init {
    if (src.isNotEmpty()) attributes["src"] = src
    if (sceneSrc.isNotEmpty()) attributes["sceneSrc"] = sceneSrc
    if (iosSrc.isNotEmpty()) attributes["iosSrc"] = iosSrc
    if (scriptSrc.isNotEmpty()) attributes["scriptSrc"] = scriptSrc
    if (code.isNotEmpty()) attributes["code"] = code
    if (sandbox.isNotEmpty()) attributes["sandbox"] = sandbox
    if (poster.isNotEmpty()) attributes["poster"] = poster
    if (scale.isNotEmpty()) attributes["scale"] = scale
    if (cameraControls.isNotEmpty()) attributes["cameraControls"] = cameraControls
    if (cameraOrbit.isNotEmpty()) attributes["cameraOrbit"] = cameraOrbit
    if (camera.isNotEmpty()) attributes["camera"] = camera
    if (cameraTarget.isNotEmpty()) attributes["cameraTarget"] = cameraTarget
    if (minCameraOrbit.isNotEmpty()) attributes["minCameraOrbit"] = minCameraOrbit
    if (maxCameraOrbit.isNotEmpty()) attributes["maxCameraOrbit"] = maxCameraOrbit
    if (fieldOfView.isNotEmpty()) attributes["fieldOfView"] = fieldOfView
    if (selectedMesh.isNotEmpty()) attributes["selectedMesh"] = selectedMesh
    if (ar.isNotEmpty()) attributes["ar"] = ar
    if (arModes.isNotEmpty()) attributes["arModes"] = arModes
    if (arScale.isNotEmpty()) attributes["arScale"] = arScale
    if (arPlacement.isNotEmpty()) attributes["arPlacement"] = arPlacement
    if (exposure.isNotEmpty()) attributes["exposure"] = exposure
    if (environmentIntensity.isNotEmpty()) attributes["environmentIntensity"] = environmentIntensity
    if (environmentImage.isNotEmpty()) attributes["environmentImage"] = environmentImage
    if (skyboxImage.isNotEmpty()) attributes["skyboxImage"] = skyboxImage
    if (shadowIntensity.isNotEmpty()) attributes["shadowIntensity"] = shadowIntensity
    if (shadowSoftness.isNotEmpty()) attributes["shadowSoftness"] = shadowSoftness
    if (toneMapping.isNotEmpty()) attributes["toneMapping"] = toneMapping
    if (bloom.isNotEmpty()) attributes["bloom"] = bloom
    if (bloomThreshold.isNotEmpty()) attributes["bloomThreshold"] = bloomThreshold
    if (bloomRadius.isNotEmpty()) attributes["bloomRadius"] = bloomRadius
    if (outline.isNotEmpty()) attributes["outline"] = outline
    if (outlineSelected.isNotEmpty()) attributes["outlineSelected"] = outlineSelected
    if (outlineColor.isNotEmpty()) attributes["outlineColor"] = outlineColor
    if (autoplay.isNotEmpty()) attributes["autoplay"] = autoplay
    if (animationName.isNotEmpty()) attributes["animationName"] = animationName
    if (variantName.isNotEmpty()) attributes["variantName"] = variantName
    if (autoRotate.isNotEmpty()) attributes["autoRotate"] = autoRotate
    if (plugins.isNotEmpty()) attributes["plugins"] = plugins
    if (xrMode.isNotEmpty()) attributes["xrMode"] = xrMode
    if (xrDepth.isNotEmpty()) attributes["xrDepth"] = xrDepth
    if (xrHands.isNotEmpty()) attributes["xrHands"] = xrHands
    if (xrSimulator.isNotEmpty()) attributes["xrSimulator"] = xrSimulator
    if (xrProfile.isNotEmpty()) attributes["xrProfile"] = xrProfile
    if (soundFeedback.isNotEmpty()) attributes["soundFeedback"] = soundFeedback
    if (xrBlocks.isNotEmpty()) attributes["xrBlocks"] = xrBlocks
    if (worldUnderstanding.isNotEmpty()) attributes["worldUnderstanding"] = worldUnderstanding
    if (spatialPaint.isNotEmpty()) attributes["spatialPaint"] = spatialPaint
    if (allowRemoteSplats.isNotEmpty()) attributes["allowRemoteSplats"] = allowRemoteSplats
    if (geminiLiveUrl.isNotEmpty()) attributes["geminiLiveUrl"] = geminiLiveUrl
    if (geminiLiveSetup.isNotEmpty()) attributes["geminiLiveSetup"] = geminiLiveSetup
    if (sharedRoom.isNotEmpty()) attributes["sharedRoom"] = sharedRoom
    if (peerName.isNotEmpty()) attributes["peerName"] = peerName
    if (peerColor.isNotEmpty()) attributes["peerColor"] = peerColor
    if (sharedRoomVoice.isNotEmpty()) attributes["sharedRoomVoice"] = sharedRoomVoice
    applyModifier(modifier)
  }
}

@Composable
@AetherNativeView("ThreeLive")
fun ThreeLive(
  src: String = "",
  sceneSrc: String = "",
  iosSrc: String = "",
  scriptSrc: String = "",
  code: String = "",
  sandbox: String = "",
  poster: String = "",
  scale: String = "",
  cameraControls: String = "",
  cameraOrbit: String = "",
  camera: String = "",
  cameraTarget: String = "",
  minCameraOrbit: String = "",
  maxCameraOrbit: String = "",
  fieldOfView: String = "",
  selectedMesh: String = "",
  ar: String = "",
  arModes: String = "",
  arScale: String = "",
  arPlacement: String = "",
  exposure: String = "",
  environmentIntensity: String = "",
  environmentImage: String = "",
  skyboxImage: String = "",
  shadowIntensity: String = "",
  shadowSoftness: String = "",
  toneMapping: String = "",
  bloom: String = "",
  bloomThreshold: String = "",
  bloomRadius: String = "",
  outline: String = "",
  outlineSelected: String = "",
  outlineColor: String = "",
  autoplay: String = "",
  animationName: String = "",
  variantName: String = "",
  autoRotate: String = "",
  plugins: String = "",
  xrMode: String = "",
  xrDepth: String = "",
  xrHands: String = "",
  xrSimulator: String = "",
  xrProfile: String = "",
  soundFeedback: String = "",
  xrBlocks: String = "",
  worldUnderstanding: String = "",
  spatialPaint: String = "",
  allowRemoteSplats: String = "",
  geminiLiveUrl: String = "",
  geminiLiveSetup: String = "",
  sharedRoom: String = "",
  peerName: String = "",
  peerColor: String = "",
  sharedRoomVoice: String = "",
  onCameraChange: (() -> Unit)? = null,
  onGesture: (() -> Unit)? = null,
  onHandlesChange: (() -> Unit)? = null,
  onHoldToAsk: (() -> Unit)? = null,
  onInteractivityEvent: (() -> Unit)? = null,
  onMeshClick: (() -> Unit)? = null,
  onObjectDetected: (() -> Unit)? = null,
  onPaintStroke: (() -> Unit)? = null,
  onPeerRtcSignal: (() -> Unit)? = null,
  onTranscript: (() -> Unit)? = null,
  onVariantApplied: (() -> Unit)? = null,
  modifier: Modifier = Modifier,
  content: (ThreeLiveNode.() -> Unit)? = null,
): ThreeLiveNode {
  val node =
    ThreeLiveNode(
      src = src,
      sceneSrc = sceneSrc,
      iosSrc = iosSrc,
      scriptSrc = scriptSrc,
      code = code,
      sandbox = sandbox,
      poster = poster,
      scale = scale,
      cameraControls = cameraControls,
      cameraOrbit = cameraOrbit,
      camera = camera,
      cameraTarget = cameraTarget,
      minCameraOrbit = minCameraOrbit,
      maxCameraOrbit = maxCameraOrbit,
      fieldOfView = fieldOfView,
      selectedMesh = selectedMesh,
      ar = ar,
      arModes = arModes,
      arScale = arScale,
      arPlacement = arPlacement,
      exposure = exposure,
      environmentIntensity = environmentIntensity,
      environmentImage = environmentImage,
      skyboxImage = skyboxImage,
      shadowIntensity = shadowIntensity,
      shadowSoftness = shadowSoftness,
      toneMapping = toneMapping,
      bloom = bloom,
      bloomThreshold = bloomThreshold,
      bloomRadius = bloomRadius,
      outline = outline,
      outlineSelected = outlineSelected,
      outlineColor = outlineColor,
      autoplay = autoplay,
      animationName = animationName,
      variantName = variantName,
      autoRotate = autoRotate,
      plugins = plugins,
      xrMode = xrMode,
      xrDepth = xrDepth,
      xrHands = xrHands,
      xrSimulator = xrSimulator,
      xrProfile = xrProfile,
      soundFeedback = soundFeedback,
      xrBlocks = xrBlocks,
      worldUnderstanding = worldUnderstanding,
      spatialPaint = spatialPaint,
      allowRemoteSplats = allowRemoteSplats,
      geminiLiveUrl = geminiLiveUrl,
      geminiLiveSetup = geminiLiveSetup,
      sharedRoom = sharedRoom,
      peerName = peerName,
      peerColor = peerColor,
      sharedRoomVoice = sharedRoomVoice,
      modifier = modifier,
    )
  content?.invoke(node)
  return node
}

@Composable
@AetherNativeView("NativeMapView")
fun NativeMapView(
  id: String? = null,
  latitude: Number? = 37.422,
  longitude: Number? = -122.0841,
  zoom: Number? = 14,
  markerTitle: String? = null,
  title: String? = null,
  width: Any? = null,
  height: Any? = null,
  style: Any? = null,
  modifier: Modifier = Modifier,
  content: (NativeMapViewNode.() -> Unit)? = null,
): NativeMapViewNode {
  val node =
    NativeMapViewNode(
      latitude = latitude?.toString() ?: "37.422",
      longitude = longitude?.toString() ?: "-122.0841",
      zoom = zoom?.toString() ?: "14",
      modifier = modifier,
    )
  if (id != null) node.attributes["id"] = id
  if (markerTitle != null) node.attributes["markerTitle"] = markerTitle
  if (title != null) node.attributes["title"] = title
  content?.invoke(node)
  return node
}

data class LottieValueOverride(
  val keyPath: List<String>? = null,
  val property: String? = null,
  val value: Any? = null,
) {
  fun toMap(): Map<String, Any?> {
    val map = LinkedHashMap<String, Any?>()
    if (keyPath != null) map["keyPath"] = keyPath
    if (property != null) map["property"] = property
    if (value != null) map["value"] = value
    return map
  }
}

open class LottieNode(
  val id: String? = null,
  val src: String? = null,
  val url: String? = null,
  val resource: String? = null,
  val poster: String? = null,
  val progress: Number? = null,
  val playbackSpeed: Number? = null,
  val progressStart: Number? = null,
  val progressEnd: Number? = null,
  val playbackState: String? = null,
  val loop: Boolean? = null,
  val contentMode: String? = null,
  val flipForRtl: Boolean? = null,
  val aspectRatio: Number? = null,
  val valueOverrides: List<LottieValueOverride>? = null,
  val cache: Boolean? = null,
  modifier: Modifier = Modifier(),
) : AetherNode("Lottie") {
  init {
    if (id != null) attributes["id"] = id
    if (src != null) attributes["src"] = src
    if (url != null) attributes["url"] = url
    if (resource != null) attributes["resource"] = resource
    if (poster != null) attributes["poster"] = poster
    if (progress != null) attributes["progress"] = progress.toDouble()
    if (playbackSpeed != null) attributes["playbackSpeed"] = playbackSpeed.toDouble()
    if (progressStart != null) attributes["progressStart"] = progressStart.toDouble()
    if (progressEnd != null) attributes["progressEnd"] = progressEnd.toDouble()
    if (playbackState != null) attributes["playbackState"] = playbackState
    if (loop != null) attributes["loop"] = loop
    if (contentMode != null) attributes["contentMode"] = contentMode
    if (flipForRtl != null) attributes["flipForRtl"] = flipForRtl
    if (aspectRatio != null) attributes["aspectRatio"] = aspectRatio.toDouble()
    if (valueOverrides != null) attributes["valueOverrides"] = valueOverrides.map { it.toMap() }
    if (cache != null) attributes["cache"] = cache
    applyModifier(modifier)
  }
}

@Composable
@AetherNativeView("Lottie")
fun Lottie(
  id: String? = null,
  src: String? = null,
  url: String? = null,
  resource: String? = null,
  poster: String? = null,
  progress: Number? = null,
  playbackSpeed: Number? = null,
  progressStart: Number? = null,
  progressEnd: Number? = null,
  playbackState: String? = null,
  loop: Boolean? = null,
  contentMode: String? = null,
  flipForRtl: Boolean? = null,
  aspectRatio: Number? = null,
  valueOverrides: List<LottieValueOverride>? = null,
  cache: Boolean? = null,
  onAnimationComplete: (() -> Unit)? = null,
  onLoad: (() -> Unit)? = null,
  onLoadError: (() -> Unit)? = null,
  width: Any? = null,
  height: Any? = null,
  style: Any? = null,
  modifier: Modifier = Modifier,
  content: (LottieNode.() -> Unit)? = null,
): LottieNode {
  val node =
    LottieNode(
      id = id,
      src = src,
      url = url,
      resource = resource,
      poster = poster,
      progress = progress,
      playbackSpeed = playbackSpeed,
      progressStart = progressStart,
      progressEnd = progressEnd,
      playbackState = playbackState,
      loop = loop,
      contentMode = contentMode,
      flipForRtl = flipForRtl,
      aspectRatio = aspectRatio,
      valueOverrides = valueOverrides,
      cache = cache,
      modifier = modifier,
    )
  content?.invoke(node)
  return node
}

class MediaSubtitleTrack(
  val src: String,
  val srclang: String? = null,
  val label: String? = null,
  val kind: String? = null,
  val isDefault: Boolean? = null,
) {
  fun toMap(): Map<String, Any?> {
    val map = LinkedHashMap<String, Any?>()
    map["src"] = src
    if (srclang != null) map["srclang"] = srclang
    if (label != null) map["label"] = label
    if (kind != null) map["kind"] = kind
    if (isDefault != null) map["isDefault"] = isDefault
    return map
  }
}

open class MediaPlayerNode(
  val id: String? = null,
  val src: String? = null,
  val manifestType: String? = null,
  val poster: String? = null,
  val autoPlay: Boolean? = null,
  val muted: Boolean? = null,
  val loop: Boolean? = null,
  val controls: Boolean? = null,
  val playsInline: Boolean? = null,
  val playbackRate: Number? = null,
  val startPosition: Number? = null,
  val objectFit: String? = null,
  val aspectRatio: Number? = null,
  val subtitles: List<MediaSubtitleTrack>? = null,
  val selectedSubtitleLang: String? = null,
  val selectedAudioLang: String? = null,
  val maxBitrateBps: Int? = null,
  val pipEnabled: Boolean? = null,
  val drmLicenseUrl: String? = null,
  val drmScheme: String? = null,
  modifier: Modifier = Modifier(),
) : AetherNode("MediaPlayer") {
  init {
    if (id != null) attributes["id"] = id
    if (src != null) attributes["src"] = src
    if (manifestType != null) attributes["manifestType"] = manifestType
    if (poster != null) attributes["poster"] = poster
    if (autoPlay != null) attributes["autoPlay"] = autoPlay
    if (muted != null) attributes["muted"] = muted
    if (loop != null) attributes["loop"] = loop
    if (controls != null) attributes["controls"] = controls
    if (playsInline != null) attributes["playsInline"] = playsInline
    if (playbackRate != null) attributes["playbackRate"] = playbackRate.toDouble()
    if (startPosition != null) attributes["startPosition"] = startPosition.toDouble()
    if (objectFit != null) attributes["objectFit"] = objectFit
    if (aspectRatio != null) attributes["aspectRatio"] = aspectRatio.toDouble()
    if (subtitles != null) attributes["subtitles"] = subtitles.map { it.toMap() }
    if (selectedSubtitleLang != null) attributes["selectedSubtitleLang"] = selectedSubtitleLang
    if (selectedAudioLang != null) attributes["selectedAudioLang"] = selectedAudioLang
    if (maxBitrateBps != null) attributes["maxBitrateBps"] = maxBitrateBps
    if (pipEnabled != null) attributes["pipEnabled"] = pipEnabled
    if (drmLicenseUrl != null) attributes["drmLicenseUrl"] = drmLicenseUrl
    if (drmScheme != null) attributes["drmScheme"] = drmScheme
    applyModifier(modifier)
  }
}

@Composable
@AetherNativeView("MediaPlayer")
fun MediaPlayer(
  id: String? = null,
  src: String? = null,
  manifestType: String? = null,
  poster: String? = null,
  autoPlay: Boolean? = null,
  muted: Boolean? = null,
  loop: Boolean? = null,
  controls: Boolean? = null,
  playsInline: Boolean? = null,
  playbackRate: Number? = null,
  startPosition: Number? = null,
  objectFit: String? = null,
  aspectRatio: Number? = null,
  subtitles: List<MediaSubtitleTrack>? = null,
  selectedSubtitleLang: String? = null,
  selectedAudioLang: String? = null,
  maxBitrateBps: Int? = null,
  pipEnabled: Boolean? = null,
  drmLicenseUrl: String? = null,
  drmScheme: String? = null,
  onLoadedMetadata: (() -> Unit)? = null,
  onTimeUpdate: (() -> Unit)? = null,
  onPlay: (() -> Unit)? = null,
  onPause: (() -> Unit)? = null,
  onEnded: (() -> Unit)? = null,
  onWaiting: (() -> Unit)? = null,
  onPlaying: (() -> Unit)? = null,
  onRateChange: (() -> Unit)? = null,
  onQualityChange: (() -> Unit)? = null,
  onTrackChange: (() -> Unit)? = null,
  onFullscreenChange: (() -> Unit)? = null,
  onError: (() -> Unit)? = null,
  width: Any? = null,
  height: Any? = null,
  style: Any? = null,
  modifier: Modifier = Modifier,
  content: (MediaPlayerNode.() -> Unit)? = null,
): MediaPlayerNode {
  val node =
    MediaPlayerNode(
      id = id,
      src = src,
      manifestType = manifestType,
      poster = poster,
      autoPlay = autoPlay,
      muted = muted,
      loop = loop,
      controls = controls,
      playsInline = playsInline,
      playbackRate = playbackRate,
      startPosition = startPosition,
      objectFit = objectFit,
      aspectRatio = aspectRatio,
      subtitles = subtitles,
      selectedSubtitleLang = selectedSubtitleLang,
      selectedAudioLang = selectedAudioLang,
      maxBitrateBps = maxBitrateBps,
      pipEnabled = pipEnabled,
      drmLicenseUrl = drmLicenseUrl,
      drmScheme = drmScheme,
      modifier = modifier,
    )
  content?.invoke(node)
  return node
}

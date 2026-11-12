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

package com.google.threelive.filament

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Matrix
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.Choreographer
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import com.google.android.filament.Box
import com.google.android.filament.Camera
import com.google.android.filament.ColorGrading
import com.google.android.filament.Engine
import com.google.android.filament.EntityManager
import com.google.android.filament.Filament
import com.google.android.filament.IndexBuffer
import com.google.android.filament.IndirectLight
import com.google.android.filament.LightManager
import com.google.android.filament.Material
import com.google.android.filament.MaterialInstance
import com.google.android.filament.RenderableManager
import com.google.android.filament.Renderer
import com.google.android.filament.Scene
import com.google.android.filament.SwapChain
import com.google.android.filament.Texture
import com.google.android.filament.TextureSampler
import com.google.android.filament.ToneMapper
import com.google.android.filament.VertexBuffer
import com.google.android.filament.Viewport
import com.google.android.filament.gltfio.AssetLoader
import com.google.android.filament.gltfio.FilamentAsset
import com.google.android.filament.gltfio.FilamentInstance
import com.google.android.filament.gltfio.Gltfio
import com.google.android.filament.gltfio.ResourceLoader
import com.google.android.filament.gltfio.UbershaderProvider
import com.google.threelive.CapturedFrame
import com.google.threelive.GltfSceneIndex
import com.google.threelive.MiniJson
import com.google.threelive.OrbitCameraState
import com.google.threelive.SplatParser
import com.google.threelive.ThreeLiveCameraOptions
import com.google.threelive.ThreeLivePick
import com.google.threelive.ThreeLivePointer
import com.google.threelive.ThreeLiveRenderer
import com.google.threelive.ThreeLiveRendererListener
import com.google.threelive.TslMaterialCompiler
import com.google.threelive.TslValidatedGraph
import com.google.threelive.XRLiveSceneCoreHelper
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.Executors

/**
 * [ThreeLiveRenderer] backed by Filament and gltfio.
 *
 * Renders the loaded GLB with an orbit camera matching the web viewer, maps glTF nodes to gltfio
 * entities for runtime transform / visibility / material changes, plays glTF animations, picks with
 * `View.pick`, and draws dynamic meshes for spatial features. Every method must be called on the
 * main thread (Filament is not thread-safe).
 */
class ThreeLiveFilamentRenderer(context: Context) : ThreeLiveRenderer {

  override var listener: ThreeLiveRendererListener? = null

  /** The orbit camera model (exposed for hosts that drive the camera themselves). */
  val orbit: OrbitCameraState = OrbitCameraState()

  /** Uniform scale multiplier applied to the loaded glTF model root (e.g. for AR scale presets). */
  var modelScale: Float = 1.0f

  /** Active tone-mapping mode (`"neutral"`, `"aces"`, `"agx"`, `"reinhard"`, or `"none"`). */
  var toneMappingMode: String = "neutral"
    private set

  /** Last host clear color (sRGB), re-applied when the tone mapper changes. */
  private var lastClearSrgb: FloatArray? = null

  private val appContext = context.applicationContext
  private val engine: Engine
  private val renderer: Renderer
  private val scene: Scene
  private val filamentView: com.google.android.filament.View
  private var colorGrading: ColorGrading
  private val camera: Camera
  private val sunEntity: Int
  private val fillLightEntity: Int
  private val studioCubemap: Texture
  private val indirectLight: IndirectLight
  private val materialProvider: UbershaderProvider
  private val assetLoader: AssetLoader
  private val resourceLoader: ResourceLoader

  private var surfaceView: SurfaceView? = null
  private var swapChain: SwapChain? = null
  private var viewportWidth = 1
  private var viewportHeight = 1

  private var asset: FilamentAsset? = null
  private var sceneIndex: GltfSceneIndex? = null
  private var nodeEntities = IntArray(0)
  private val entityToNode = HashMap<Int, Int>()
  private val hiddenEntities = HashSet<Int>()
  private var materialInstances: Array<MutableList<MaterialInstance>> = emptyArray()
  private val ownedTslMaterials = ArrayList<Material>()
  private val ownedTslInstances = ArrayList<MaterialInstance>()
  private var tslGraphsByIndex: Array<TslValidatedGraph?> = emptyArray()
  private var tslBuffersByIndex: Array<FloatArray?> = emptyArray()
  private var tslUsesFilamat: BooleanArray = BooleanArray(0)
  private var tslElapsedSec = 0f

  /** Whether [asset] was loaded instanced (and keeps its source data) for sim spawners. */
  private var instancedAsset = false

  /** A copy of a template node's subtree, from an extra gltfio instance of [asset]. */
  private class SimInstance(
    val template: Int,
    val entity: Int,
    val subtree: IntArray,
    val scale: FloatArray,
  ) {
    var visible = false
  }

  private val simInstances = HashMap<Int, SimInstance>()
  /** Removed instances kept for reuse (gltfio cannot destroy a single instance). */
  private val freeSimInstances = HashMap<Int, ArrayList<SimInstance>>()
  private var nextSimInstanceId = 1
  /** Original material instances of renderables showing the hit flash. */
  private val flashed = HashMap<Int, Array<MaterialInstance>>()

  private var playingAnimation: Int? = null
  private var animationTime = 0.0

  private val dynamicMeshes = HashMap<Int, DynamicMesh>()
  private var nextDynamicId = 1
  private var arSurfacePreviewEnabled = false
  private var arSurfaceGroundY = -0.95f
  private var arGridMeshId = -1
  private var arReticleMeshId = -1
  private var templateAsset: FilamentAsset? = null
  private var templateMaterial: MaterialInstance? = null
  private var splatTemplateAsset: FilamentAsset? = null
  private var splatTemplateMaterial: MaterialInstance? = null
  private var compiledSplatMaterial: Material? = null
  private var gaussianTexture: Texture? = null
  private val hasFilamatAsset: Boolean =
    try {
      appContext.assets.open(SPLAT_FILAMAT_ASSET).close()
      true
    } catch (e: Throwable) {
      false
    }

  override val supportsGpuSplats: Boolean
    get() = hasFilamatAsset

  private val choreographer = Choreographer.getInstance()
  private val mainHandler = Handler(Looper.getMainLooper())
  private var lastFrameNanos = 0L
  private var pointerDown = false
  private var disposed = false

  private var pendingCapture: Pair<Int, (CapturedFrame?) -> Unit>? = null
  private var captureInFlight = false
  private val encoder = Executors.newSingleThreadExecutor { r ->
    Thread(r, "three-live-capture").apply { isDaemon = true }
  }
  private val cameraWorld = FloatArray(16)
  private val projScratch = DoubleArray(16)
  private val eye = DoubleArray(3)
  private val target = DoubleArray(3)
  private val rootMatrix = FloatArray(16)
  private val scratch16 = FloatArray(16)

  private val frameCallback =
    object : Choreographer.FrameCallback {
      override fun doFrame(frameTimeNanos: Long) {
        renderFrame(frameTimeNanos)
      }
    }

  init {
    Filament.init()
    Gltfio.init()
    engine = Engine.create()
    renderer = engine.createRenderer()
    scene = engine.createScene()
    filamentView = engine.createView()
    camera = engine.createCamera(engine.entityManager.create())
    filamentView.camera = camera
    filamentView.scene = scene
    colorGrading =
      ColorGrading.Builder().toneMapper(ToneMapper.PBRNeutralToneMapper()).build(engine)
    filamentView.colorGrading = colorGrading
    setClearColor(null)

    // Key directional light matching Web's default key light from (+0.5, +1.0, +0.8).
    sunEntity = EntityManager.get().create()
    LightManager.Builder(LightManager.Type.DIRECTIONAL)
      .color(1f, 0.99f, 0.97f)
      .intensity(SUN_LUX)
      .direction(-0.5f, -1.0f, -0.8f)
      .castShadows(true)
      .build(engine, sunEntity)
    scene.addEntity(sunEntity)

    // Cool studio fill light matching Web's studio fill lobe from (-0.85, +0.45, -0.35).
    fillLightEntity = EntityManager.get().create()
    LightManager.Builder(LightManager.Type.DIRECTIONAL)
      .color(0.85f, 0.92f, 1.0f)
      .intensity(FILL_LUX)
      .direction(0.85f, -0.45f, 0.35f)
      .castShadows(false)
      .build(engine, fillLightEntity)
    scene.addEntity(fillLightEntity)

    // Procedural studio reflection cubemap + 2-band SH sky/ground hemisphere irradiance matching
    // three-view.ts's getStudioRadiance(R, roughness) and envDiffuse gradient.
    studioCubemap = createStudioReflectionCubemap(engine)
    indirectLight =
      IndirectLight.Builder()
        .reflections(studioCubemap)
        .irradiance(2, STUDIO_IRRADIANCE_SH)
        .intensity(AMBIENT_LUX)
        .build(engine)
    scene.indirectLight = indirectLight

    materialProvider = UbershaderProvider(engine)
    assetLoader = AssetLoader(engine, materialProvider, EntityManager.get())
    resourceLoader = ResourceLoader(engine)
  }

  @SuppressLint("ClickableViewAccessibility")
  override fun createView(context: Context): View {
    surfaceView?.let {
      return it
    }
    val sv = SurfaceView(context)
    sv.holder.addCallback(
      object : SurfaceHolder.Callback {
        override fun surfaceCreated(holder: SurfaceHolder) {
          if (disposed) return
          swapChain?.let { engine.destroySwapChain(it) }
          swapChain = engine.createSwapChain(holder.surface)
          lastFrameNanos = 0L
          choreographer.postFrameCallback(frameCallback)
        }

        override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
          viewportWidth = width.coerceAtLeast(1)
          viewportHeight = height.coerceAtLeast(1)
          filamentView.viewport = Viewport(0, 0, viewportWidth, viewportHeight)
        }

        override fun surfaceDestroyed(holder: SurfaceHolder) {
          choreographer.removeFrameCallback(frameCallback)
          swapChain?.let {
            engine.destroySwapChain(it)
            // The surface is gone once this returns, so wait for Filament to release it.
            engine.flushAndWait()
          }
          swapChain = null
        }
      }
    )
    sv.setOnTouchListener(TouchHandler(context))
    surfaceView = sv
    return sv
  }

  /** Immediately clears the loaded scene and dynamic meshes so the viewport renders blank. */
  override fun clear() {
    if (disposed) return
    destroyAsset()
    clearDynamicMeshes()
  }

  override fun load(glb: ByteBuffer) {
    if (disposed) return
    destroyAsset()
    clearDynamicMeshes()
    val index = GltfSceneIndex.fromGlb(glb) ?: return
    val src = glb.duplicate()
    src.rewind()
    // Scenes with `xr-live-sim` spawners load instanced and keep their source data so spawned
    // copies share GPU buffers and textures with the template (gltfio requires both).
    instancedAsset = hasSimSpawners(glb)
    val loaded =
      (if (instancedAsset) {
        assetLoader.createInstancedAsset(src, arrayOfNulls<FilamentInstance>(1))
      } else {
        assetLoader.createAsset(src)
      }) ?: return
    resourceLoader.loadResources(loaded)
    scene.addEntities(loaded.entities)
    asset = loaded
    sceneIndex = index
    mapNodes(loaded, index)
    if (!instancedAsset) loaded.releaseSourceData()

    val box = loaded.boundingBox
    val c = box.center
    val h = box.halfExtent
    val radius = Math.sqrt((h[0] * h[0] + h[1] * h[1] + h[2] * h[2]).toDouble())
    orbit.setBounds(doubleArrayOf(c[0].toDouble(), c[1].toDouble(), c[2].toDouble()), radius)
    val animCount = loaded.instance?.animator?.animationCount ?: 0
    playingAnimation = if (animCount > 0) -1 else null
    animationTime = 0.0
    applyPostprocessingTraits(glb)
    if (arSurfacePreviewEnabled) {
      attachArSurfacePreviewMeshes(arSurfaceGroundY)
    }
  }

  /**
   * Configures Filament's [ColorGrading] tone mapper (`"neutral"`, `"aces"`, `"agx"`, `"reinhard"`,
   * or `"none"`).
   */
  override fun setToneMapping(mode: String) {
    if (disposed) return
    val normalized = normalizeToneMappingMode(mode)
    toneMappingMode = normalized
    val prev = colorGrading
    colorGrading = ColorGrading.Builder().toneMapper(toneMapperFor(normalized)).build(engine)
    filamentView.colorGrading = colorGrading
    engine.destroyColorGrading(prev)
    // The clear color is pre-inverted through the active curve; recompute it for the new mode.
    setClearColor(lastClearSrgb)
  }

  /** Configures Filament's post-processing bloom pass. */
  fun setBloomOptions(enabled: Boolean, strength: Float = 0.35f) {
    if (disposed) return
    filamentView.bloomOptions =
      com.google.android.filament.View.BloomOptions().apply {
        this.enabled = enabled && strength > 0f
        this.strength = strength.coerceIn(0f, 1f)
      }
  }

  private fun applyPostprocessingTraits(glb: ByteBuffer) {
    val traits =
      try {
        XRLiveSceneCoreHelper.extractNodeTraits(glb.duplicate().order(ByteOrder.LITTLE_ENDIAN))
      } catch (e: RuntimeException) {
        emptyList()
      }
    val bloomTrait =
      traits.mapNotNull { it.bloom }.filter { it.enabled }.maxByOrNull { it.strength }
    if (bloomTrait != null) {
      setBloomOptions(true, bloomTrait.strength.toFloat())
    } else {
      setBloomOptions(false, 0f)
    }
  }

  override fun setCameraOptions(options: ThreeLiveCameraOptions) {
    orbit.applyOptions(options)
    orbit.snap()
  }

  override fun setClearColor(rgba: FloatArray?) {
    if (disposed) return
    lastClearSrgb = rgba?.copyOf()
    // sRGB #0B1220 by default, Web's dark studio backdrop.
    val srgb = rgba?.takeIf { it.size >= 3 } ?: floatArrayOf(0.0431f, 0.0706f, 0.1255f, 1f)
    val linearRgb = clearLinearFor(toneMappingMode, srgb[0], srgb[1], srgb[2])
    renderer.clearOptions =
      Renderer.ClearOptions().apply {
        clear = true
        // Pre-tonemapped linear HDR so the active tone mapper + sRGB OETF outputs `srgb`.
        clearColor =
          floatArrayOf(linearRgb[0], linearRgb[1], linearRgb[2], srgb.getOrElse(3) { 1f })
      }
  }

  override fun setNodeTransform(
    nodeIndex: Int,
    translation: FloatArray,
    rotation: FloatArray,
    scale: FloatArray,
  ) {
    val entity = nodeEntities.getOrElse(nodeIndex) { 0 }
    if (entity == 0) return
    val tm = engine.transformManager
    val ti = tm.getInstance(entity)
    if (ti == 0) return
    tm.setTransform(ti, composeTrs(translation, rotation, scale, scratch16))
  }

  override fun setNodeVisible(nodeIndex: Int, visible: Boolean) {
    val entity = nodeEntities.getOrElse(nodeIndex) { 0 }
    if (entity == 0) return
    val rm = engine.renderableManager
    val ri = rm.getInstance(entity)
    if (visible) hiddenEntities.remove(entity) else hiddenEntities.add(entity)
    if (ri != 0) rm.setLayerMask(ri, 0xFF, if (visible) VISIBLE_LAYER else 0)
  }

  override fun setMaterialFactors(
    materialIndex: Int,
    baseColorFactor: FloatArray,
    emissiveFactor: FloatArray,
    metallicFactor: Float,
    roughnessFactor: Float,
  ) {
    val r = srgbToLinear(baseColorFactor.getOrElse(0) { 1f })
    val g = srgbToLinear(baseColorFactor.getOrElse(1) { 1f })
    val b = srgbToLinear(baseColorFactor.getOrElse(2) { 1f })
    val a = baseColorFactor.getOrElse(3) { 1f }.coerceIn(0f, 1f)
    val er = srgbToLinear(emissiveFactor.getOrElse(0) { 0f })
    val eg = srgbToLinear(emissiveFactor.getOrElse(1) { 0f })
    val eb = srgbToLinear(emissiveFactor.getOrElse(2) { 0f })
    val calMetallic = effectiveMetallic(metallicFactor)
    val calRoughness = roughnessFactor.coerceIn(0.04f, 1f)
    for (mi in materialInstances.getOrNull(materialIndex) ?: return) {
      val m = mi.material
      if (m.hasParameter("baseColorFactor") && baseColorFactor.size >= 4) {
        mi.setParameter("baseColorFactor", r, g, b, a)
      }
      if (m.hasParameter("emissiveFactor") && emissiveFactor.size >= 3) {
        mi.setParameter("emissiveFactor", er, eg, eb)
      }
      if (m.hasParameter("metallicFactor")) mi.setParameter("metallicFactor", calMetallic)
      if (m.hasParameter("roughnessFactor")) mi.setParameter("roughnessFactor", calRoughness)
    }
  }

  override fun setMaterialAlphaCutoff(materialIndex: Int, alphaCutoff: Float) {
    for (mi in materialInstances.getOrNull(materialIndex) ?: return) {
      if (mi.material.blendingMode == Material.BlendingMode.MASKED) mi.setMaskThreshold(alphaCutoff)
    }
  }

  override fun setMaterialTslUniforms(materialIndex: Int, buf68: FloatArray) {
    if (disposed || materialIndex !in tslBuffersByIndex.indices || buf68.size < 65) return
    val dst = tslBuffersByIndex[materialIndex] ?: return
    buf68.copyInto(dst, 0, 0, minOf(dst.size, buf68.size))
    tslElapsedSec = dst[64]
    applyTslBufferToMaterial(materialIndex, dst)
  }

  override fun setMaterialUniform(
    materialName: String,
    uniformName: String,
    value: FloatArray,
  ): Boolean {
    if (disposed) return false
    val idx = sceneIndex ?: return false
    val wildcard = materialName == "*" || materialName.isEmpty()
    var updated = false
    for (m in tslGraphsByIndex.indices) {
      if (!wildcard && idx.materialNames.getOrNull(m) != materialName) continue
      val g = tslGraphsByIndex[m] ?: continue
      val buf = tslBuffersByIndex[m] ?: continue
      val slot = g.uniformSlotByName[uniformName] ?: continue
      val vec4 = TslMaterialCompiler.packUniformVec4(slot.type, value) ?: continue
      val b = slot.slot * 4
      buf[b] = vec4[0]
      buf[b + 1] = vec4[1]
      buf[b + 2] = vec4[2]
      buf[b + 3] = vec4[3]
      applyTslBufferToMaterial(m, buf)
      updated = true
    }
    return updated
  }

  private fun applyTslBufferToMaterial(materialIndex: Int, buf68: FloatArray) {
    val g = tslGraphsByIndex.getOrNull(materialIndex) ?: return
    if (tslUsesFilamat.getOrElse(materialIndex) { false }) {
      for (mi in materialInstances.getOrNull(materialIndex) ?: return) {
        TslFilamatBridge.bindUniformBuffer(mi, buf68)
      }
      return
    }
    val idx = sceneIndex ?: return
    val eval = g.evaluateFallbackFactors(buf68)
    val baseBc = idx.materialBaseColors.getOrElse(materialIndex) { floatArrayOf(1f, 1f, 1f, 1f) }
    val bc =
      floatArrayOf(
        eval.baseColor?.get(0) ?: baseBc[0],
        eval.baseColor?.get(1) ?: baseBc[1],
        eval.baseColor?.get(2) ?: baseBc[2],
        eval.opacity ?: baseBc[3],
      )
    val em =
      eval.emissive ?: idx.materialEmissive.getOrElse(materialIndex) { floatArrayOf(0f, 0f, 0f) }
    val met = eval.metalness ?: idx.materialMetallic.getOrElse(materialIndex) { 1f }
    val rgh = eval.roughness ?: idx.materialRoughness.getOrElse(materialIndex) { 1f }
    setMaterialFactors(materialIndex, bc, em, met, rgh)
  }

  override fun sceneRootMatrix(out: FloatArray): Boolean {
    if (asset == null || out.size < 16) return false
    orbit.turntableMatrix(out)
    val s = modelScale
    if (s.isFinite() && s > 0f && kotlin.math.abs(s - 1f) > 1e-4f) {
      out[0] *= s
      out[1] *= s
      out[2] *= s
      out[4] *= s
      out[5] *= s
      out[6] *= s
      out[8] *= s
      out[9] *= s
      out[10] *= s
    }
    return true
  }

  override fun cameraMatrices(world: FloatArray, projection: FloatArray): Boolean {
    if (disposed || world.size < 16 || projection.size < 16 || viewportWidth <= 0) return false
    // Not rendered yet: the camera matrix is written on the first frame.
    if (cameraWorld[15] == 0f) return false
    System.arraycopy(cameraWorld, 0, world, 0, 16)
    val m = camera.getProjectionMatrix(projScratch)
    for (i in 0 until 16) projection[i] = m[i].toFloat()
    return true
  }

  override fun playAnimation(animationIndex: Int) {
    val count = asset?.instance?.animator?.animationCount ?: 0
    if (animationIndex >= count) return
    playingAnimation = animationIndex
    animationTime = 0.0
  }

  override fun stopAnimation() {
    playingAnimation = null
  }

  override fun addDynamicMesh(
    positions: FloatArray,
    normals: FloatArray?,
    indices: IntArray,
    color: FloatArray,
  ): Int {
    if (disposed) return -1
    val material = dynamicMaterial() ?: return -1
    val mi = MaterialInstance.duplicate(material, "three-live-dynamic")
    setColor(mi, color)
    val entity = EntityManager.get().create()
    val mesh = DynamicMesh(entity, mi)
    if (!uploadGeometry(mesh, positions, indices, create = true)) {
      engine.destroyMaterialInstance(mi)
      EntityManager.get().destroy(entity)
      return -1
    }
    scene.addEntity(entity)
    val id = nextDynamicId++
    dynamicMeshes[id] = mesh
    return id
  }

  override fun updateDynamicMesh(
    meshId: Int,
    positions: FloatArray,
    normals: FloatArray?,
    indices: IntArray,
  ) {
    val mesh = dynamicMeshes[meshId] ?: return
    uploadGeometry(mesh, positions, indices, create = false)
  }

  override fun setDynamicMeshTransform(meshId: Int, matrix: FloatArray) {
    val mesh = dynamicMeshes[meshId] ?: return
    if (matrix.size < 16) return
    val tm = engine.transformManager
    if (!tm.hasComponent(mesh.entity)) tm.create(mesh.entity)
    tm.setTransform(tm.getInstance(mesh.entity), matrix)
  }

  override fun setDynamicMeshColor(meshId: Int, color: FloatArray) {
    dynamicMeshes[meshId]?.let { setColor(it.material, color) }
  }

  override fun removeDynamicMesh(meshId: Int) {
    dynamicMeshes.remove(meshId)?.let { destroyDynamicMesh(it) }
  }

  override fun addSplatMesh(
    positions: FloatArray,
    uvs: FloatArray,
    colors: ByteArray,
    indices: IntArray,
  ): Int {
    if (disposed) return -1
    val material = splatMaterial() ?: return -1
    val mi = MaterialInstance.duplicate(material, "three-live-splat")
    mi.setDepthWrite(false)
    val entity = EntityManager.get().create()
    val mesh = DynamicMesh(entity, mi)
    if (!uploadSplatGeometry(mesh, positions, uvs, colors, indices, create = true)) {
      engine.destroyMaterialInstance(mi)
      EntityManager.get().destroy(entity)
      return -1
    }
    scene.addEntity(entity)
    val id = nextDynamicId++
    dynamicMeshes[id] = mesh
    return id
  }

  override fun updateSplatMesh(
    meshId: Int,
    positions: FloatArray,
    uvs: FloatArray,
    colors: ByteArray,
    indices: IntArray,
  ) {
    val mesh = dynamicMeshes[meshId] ?: return
    val unused = uploadSplatGeometry(mesh, positions, uvs, colors, indices, create = false)
  }

  override fun updateSplatMeshIndices(meshId: Int, indices: IntArray) {
    val mesh = dynamicMeshes[meshId] ?: return
    val vb = mesh.vertexBuffer ?: return
    val indexCount = indices.size - indices.size % 3
    if (indexCount <= 0) return
    val vertexCount = vb.vertexCount
    if (indices.any { it < 0 || it >= vertexCount }) return
    val ibuf = ByteBuffer.allocateDirect(indexCount * 4).order(ByteOrder.nativeOrder())
    ibuf.asIntBuffer().put(indices, 0, indexCount)
    val existingIb = mesh.indexBuffer
    if (existingIb != null && existingIb.indexCount == indexCount) {
      existingIb.setBuffer(engine, ibuf)
      return
    }
    val ib =
      IndexBuffer.Builder()
        .indexCount(indexCount)
        .bufferType(IndexBuffer.Builder.IndexType.UINT)
        .build(engine)
    ib.setBuffer(engine, ibuf)
    val rm = engine.renderableManager
    val ri = rm.getInstance(mesh.entity)
    if (ri != 0) {
      rm.setGeometryAt(ri, 0, RenderableManager.PrimitiveType.TRIANGLES, vb, ib, 0, indexCount)
    }
    existingIb?.let { engine.destroyIndexBuffer(it) }
    mesh.indexBuffer = ib
  }

  override fun setArSurfacePreviewEnabled(enabled: Boolean, groundY: Float) {
    if (disposed) return
    arSurfacePreviewEnabled = enabled
    arSurfaceGroundY = groundY
    detachArSurfacePreviewMeshes()
    if (enabled) {
      attachArSurfacePreviewMeshes(groundY)
    }
  }

  private fun detachArSurfacePreviewMeshes() {
    if (arGridMeshId >= 0) {
      removeDynamicMesh(arGridMeshId)
      arGridMeshId = -1
    }
    if (arReticleMeshId >= 0) {
      removeDynamicMesh(arReticleMeshId)
      arReticleMeshId = -1
    }
  }

  private fun attachArSurfacePreviewMeshes(groundY: Float) {
    val (gridPos, gridIdx) =
      com.google.threelive.ThreeLiveArSurfaceGeometry.buildFloorGridGeometry(
        y = groundY - 0.01f,
        halfExtent = 2.0f,
        divisions = 8,
      )
    arGridMeshId =
      addDynamicMesh(
        positions = gridPos,
        normals = null,
        indices = gridIdx,
        color = com.google.threelive.ThreeLiveArSurfaceGeometry.DEFAULT_GRID_COLOR,
      )
    val (retPos, retIdx) =
      com.google.threelive.ThreeLiveArSurfaceGeometry.buildReticleGeometry(
        y = groundY,
        innerRadius = 0.52f,
        outerRadius = 0.60f,
      )
    arReticleMeshId =
      addDynamicMesh(
        positions = retPos,
        normals = null,
        indices = retIdx,
        color = com.google.threelive.ThreeLiveArSurfaceGeometry.DEFAULT_RETICLE_COLOR,
      )
  }

  override fun dispose() {
    if (disposed) return
    disposed = true
    choreographer.removeFrameCallback(frameCallback)
    listener = null
    pendingCapture?.second?.invoke(null)
    pendingCapture = null
    encoder.shutdown()
    clearDynamicMeshes()
    destroyAsset()
    templateAsset?.let {
      resourceLoader.evictResourceData()
      assetLoader.destroyAsset(it)
    }
    templateAsset = null
    templateMaterial = null
    splatTemplateAsset?.let {
      resourceLoader.evictResourceData()
      assetLoader.destroyAsset(it)
    }
    splatTemplateAsset = null
    if (compiledSplatMaterial != null) {
      splatTemplateMaterial?.let { engine.destroyMaterialInstance(it) }
    }
    splatTemplateMaterial = null
    compiledSplatMaterial?.let { engine.destroyMaterial(it) }
    compiledSplatMaterial = null
    gaussianTexture?.let { engine.destroyTexture(it) }
    gaussianTexture = null
    resourceLoader.destroy()
    assetLoader.destroy()
    materialProvider.destroyMaterials()
    materialProvider.destroy()
    scene.removeEntity(sunEntity)
    engine.lightManager.destroy(sunEntity)
    EntityManager.get().destroy(sunEntity)
    scene.removeEntity(fillLightEntity)
    engine.lightManager.destroy(fillLightEntity)
    EntityManager.get().destroy(fillLightEntity)
    engine.destroyIndirectLight(indirectLight)
    engine.destroyTexture(studioCubemap)
    swapChain?.let { engine.destroySwapChain(it) }
    swapChain = null
    engine.flushAndWait()
    engine.destroyRenderer(renderer)
    engine.destroyView(filamentView)
    engine.destroyColorGrading(colorGrading)
    engine.destroyScene(scene)
    engine.destroyCameraComponent(camera.entity)
    EntityManager.get().destroy(camera.entity)
    engine.destroy()
    surfaceView = null
  }

  // ---- xr-live-sim ------------------------------------------------------------------------------

  /** Whether the GLB declares any `extras.xr.spawner` node. */
  private fun hasSimSpawners(glb: ByteBuffer): Boolean {
    val json =
      try {
        XRLiveSceneCoreHelper.extractGlbJsonChunk(glb.duplicate().order(ByteOrder.LITTLE_ENDIAN))
      } catch (e: RuntimeException) {
        null
      } ?: return false
    val root = MiniJson.parseObjectOrNull(json) ?: return false
    return MiniJson.asList(root["nodes"]).orEmpty().any { n ->
      val xr = MiniJson.asMap(MiniJson.asMap(MiniJson.asMap(n)?.get("extras"))?.get("xr"))
      xr?.get("spawner") != null
    }
  }

  /** [entity] and every descendant entity. */
  private fun subtreeOf(entity: Int): IntArray {
    val tm = engine.transformManager
    val out = ArrayList<Int>()
    val stack = ArrayDeque<Int>()
    stack.add(entity)
    while (stack.isNotEmpty() && out.size < MAX_SUBTREE) {
      val e = stack.removeLast()
      out += e
      val ti = tm.getInstance(e)
      if (ti == 0) continue
      tm.getChildren(ti, IntArray(tm.getChildCount(ti))).forEach { stack.add(it) }
    }
    return out.toIntArray()
  }

  /** World scale of [entity] relative to the asset root (product of local transforms). */
  private fun scaleUnderRoot(entity: Int, root: Int): FloatArray {
    val tm = engine.transformManager
    var m = DoubleArray(16).also { for (k in 0 until 16 step 5) it[k] = 1.0 }
    var e = entity
    var depth = 0
    val local = FloatArray(16)
    while (e != 0 && e != root && depth < MAX_DEPTH) {
      val ti = tm.getInstance(e)
      if (ti == 0) break
      tm.getTransform(ti, local)
      val l = DoubleArray(16) { local[it].toDouble() }
      m = com.google.threelive.XRSpatialMath.mat4Multiply(l, m, DoubleArray(16))
      e = tm.getParent(ti)
      depth++
    }
    val s = com.google.threelive.XRSpatialMath.extractScale(m)
    return floatArrayOf(s[0].toFloat(), s[1].toFloat(), s[2].toFloat())
  }

  private fun setSubtreeLayer(subtree: IntArray, visible: Boolean) {
    val rm = engine.renderableManager
    for (e in subtree) {
      val ri = rm.getInstance(e)
      if (ri != 0) rm.setLayerMask(ri, 0xFF, if (visible) VISIBLE_LAYER else 0)
    }
  }

  override fun instantiateNode(templateNodeIndex: Int): Int {
    if (disposed || !instancedAsset) return -1
    val a = asset ?: return -1
    val template = nodeEntities.getOrElse(templateNodeIndex) { 0 }
    if (template == 0) return -1
    val inst =
      freeSimInstances[templateNodeIndex]?.removeLastOrNull()
        ?: run {
          if (simInstances.size + freeSimInstances.values.sumOf { it.size } >= MAX_SIM_INSTANCES) {
            return -1
          }
          val primary = a.instance?.entities ?: return -1
          val k = primary.indexOf(template)
          if (k < 0) return -1
          val copy = assetLoader.createInstance(a) ?: return -1
          val entity = copy.entities.getOrNull(k) ?: return -1
          val tm = engine.transformManager
          val ti = tm.getInstance(entity)
          val rootTi = tm.getInstance(a.root)
          if (ti == 0 || rootTi == 0) return -1
          // Re-parent the copy under the scene root so poses are scene-space like glTF nodes.
          tm.setParent(ti, rootTi)
          val subtree = subtreeOf(entity)
          scene.addEntities(subtree)
          SimInstance(templateNodeIndex, entity, subtree, scaleUnderRoot(template, a.root))
        }
    inst.visible = false
    setSubtreeLayer(inst.subtree, false)
    val id = nextSimInstanceId++
    simInstances[id] = inst
    return id
  }

  override fun setInstancePose(instanceId: Int, position: FloatArray, rotation: FloatArray) {
    val inst = simInstances[instanceId] ?: return
    if (position.size < 3 || rotation.size < 4) return
    val tm = engine.transformManager
    val ti = tm.getInstance(inst.entity)
    if (ti != 0) tm.setTransform(ti, composeTrs(position, rotation, inst.scale, scratch16))
  }

  override fun setInstanceVisible(instanceId: Int, visible: Boolean) {
    val inst = simInstances[instanceId] ?: return
    if (inst.visible == visible) return
    inst.visible = visible
    setSubtreeLayer(inst.subtree, visible)
  }

  override fun removeInstance(instanceId: Int) {
    val inst = simInstances.remove(instanceId) ?: return
    setFlash(inst.subtree, false)
    inst.visible = false
    setSubtreeLayer(inst.subtree, false)
    freeSimInstances.getOrPut(inst.template) { ArrayList() }.add(inst)
  }

  override fun setNodeFlash(nodeIndex: Int, on: Boolean) {
    val entity = nodeEntities.getOrElse(nodeIndex) { 0 }
    if (entity != 0) setFlash(subtreeOf(entity), on)
  }

  override fun setInstanceFlash(instanceId: Int, on: Boolean) {
    simInstances[instanceId]?.let { setFlash(it.subtree, on) }
  }

  /**
   * Swaps the renderables of [entities] to red-emissive duplicates of their materials ([on]), or
   * back. Duplicates keep textures and factors, and other nodes sharing a material are unaffected.
   */
  private fun setFlash(entities: IntArray, on: Boolean) {
    val rm = engine.renderableManager
    for (e in entities) {
      val ri = rm.getInstance(e)
      if (ri == 0) continue
      if (on) {
        if (flashed.containsKey(e)) continue
        val count = rm.getPrimitiveCount(ri)
        val originals = Array(count) { rm.getMaterialInstanceAt(ri, it) }
        for (p in 0 until count) {
          val dup = MaterialInstance.duplicate(originals[p], "xr-sim-flash")
          if (dup.material.hasParameter("emissiveFactor")) {
            dup.setParameter(
              "emissiveFactor",
              FLASH_EMISSIVE[0],
              FLASH_EMISSIVE[1],
              FLASH_EMISSIVE[2],
            )
          }
          rm.setMaterialInstanceAt(ri, p, dup)
        }
        flashed[e] = originals
      } else {
        val originals = flashed.remove(e) ?: continue
        for (p in originals.indices) {
          val dup = rm.getMaterialInstanceAt(ri, p)
          rm.setMaterialInstanceAt(ri, p, originals[p])
          if (dup !== originals[p]) engine.destroyMaterialInstance(dup)
        }
      }
    }
  }

  private fun restoreAllFlashes() {
    if (flashed.isEmpty()) return
    setFlash(flashed.keys.toIntArray(), false)
    flashed.clear()
  }

  override fun setCameraFollow(
    target: DoubleArray?,
    polarDeg: Double,
    distance: Double,
    reframe: Boolean,
  ) {
    orbit.follow(target)
    if (target != null && reframe) orbit.frameFollow(polarDeg, distance)
  }

  /** Spawned instance owning [entity] (itself or an ancestor), or `-1`. */
  private fun instanceOfEntity(entity: Int): Int {
    if (simInstances.isEmpty()) return -1
    val tm = engine.transformManager
    var e = entity
    var depth = 0
    while (e != 0 && depth < MAX_DEPTH) {
      for ((id, inst) in simInstances) if (inst.entity == e) return id
      val ti = tm.getInstance(e)
      if (ti == 0) return -1
      e = tm.getParent(ti)
      depth++
    }
    return -1
  }

  // ---- Frame loop ------------------------------------------------------------------------------

  private fun renderFrame(frameTimeNanos: Long) {
    if (disposed) return
    choreographer.postFrameCallback(frameCallback)
    val dt = if (lastFrameNanos == 0L) 0.0 else (frameTimeNanos - lastFrameNanos) / 1e9
    lastFrameNanos = frameTimeNanos

    orbit.step(dt, SystemClock.uptimeMillis(), pointerDown)?.let { listener?.onCameraChange(it) }
    asset?.let { a ->
      val tm = engine.transformManager
      val ri = tm.getInstance(a.root)
      if (ri != 0) {
        orbit.turntableMatrix(rootMatrix)
        val s = modelScale
        if (s.isFinite() && s > 0f && kotlin.math.abs(s - 1f) > 1e-4f) {
          rootMatrix[0] *= s
          rootMatrix[1] *= s
          rootMatrix[2] *= s
          rootMatrix[4] *= s
          rootMatrix[5] *= s
          rootMatrix[6] *= s
          rootMatrix[8] *= s
          rootMatrix[9] *= s
          rootMatrix[10] *= s
        }
        tm.setTransform(ri, rootMatrix)
      }
    }
    orbit.eye(eye)
    orbit.target(target)
    camera.lookAt(eye[0], eye[1], eye[2], target[0], target[1], target[2], 0.0, 1.0, 0.0)
    val aspect = viewportWidth.toDouble() / viewportHeight
    val far = Math.max(orbit.boundsRadius * 20, 100.0)
    camera.setProjection(orbit.fieldOfViewDeg, aspect, 0.05, far, Camera.Fov.VERTICAL)
    camera.getModelMatrix(cameraWorld)

    advanceAnimation(dt)
    if (dt > 0.0 && tslGraphsByIndex.any { it?.usesTime == true }) {
      tslElapsedSec =
        TslMaterialCompiler.safeMod(
          tslElapsedSec + dt.toFloat(),
          TslMaterialCompiler.TIME_PERIOD_SEC,
        )
      for (m in tslGraphsByIndex.indices) {
        val g = tslGraphsByIndex[m] ?: continue
        val buf = tslBuffersByIndex[m] ?: continue
        if (g.usesTime) {
          buf[64] = tslElapsedSec
          applyTslBufferToMaterial(m, buf)
        }
      }
    }
    listener?.onFrame(dt, cameraWorld)

    val sc = swapChain ?: return
    if (renderer.beginFrame(sc, frameTimeNanos)) {
      renderer.render(filamentView)
      pendingCapture?.let { (maxEdge, callback) ->
        pendingCapture = null
        readFrame(maxEdge, callback)
      }
      renderer.endFrame()
    }
  }

  override fun captureFrame(maxEdge: Int, callback: (CapturedFrame?) -> Unit) {
    mainHandler.post {
      if (disposed || swapChain == null || captureInFlight || pendingCapture != null) {
        callback(null)
      } else {
        pendingCapture = maxEdge to callback
      }
    }
  }

  /**
   * Reads back the frame just rendered (inside beginFrame / endFrame) and encodes it off-thread.
   */
  private fun readFrame(maxEdge: Int, callback: (CapturedFrame?) -> Unit) {
    val w = viewportWidth
    val h = viewportHeight
    val world = cameraWorld.copyOf()
    val proj =
      camera.getProjectionMatrix(DoubleArray(16)).let { m -> FloatArray(16) { m[it].toFloat() } }
    val pixels = ByteBuffer.allocateDirect(w * h * 4)
    captureInFlight = true
    val descriptor =
      Texture.PixelBufferDescriptor(
        pixels,
        Texture.Format.RGBA,
        Texture.Type.UBYTE,
        1,
        0,
        0,
        w,
        mainHandler,
      ) {
        captureInFlight = false
        encoder.execute { callback(encodeJpeg(pixels, w, h, maxEdge, world, proj)) }
      }
    try {
      renderer.readPixels(0, 0, w, h, descriptor)
    } catch (e: RuntimeException) {
      captureInFlight = false
      callback(null)
    }
  }

  private fun advanceAnimation(dt: Double) {
    val index = playingAnimation ?: return
    val animator = asset?.instance?.animator ?: return
    animationTime += dt
    val count = animator.animationCount
    if (index < 0) {
      for (i in 0 until count) applyLooped(animator, i)
    } else if (index < count) {
      applyLooped(animator, index)
    }
    animator.updateBoneMatrices()
  }

  private fun applyLooped(animator: com.google.android.filament.gltfio.Animator, i: Int) {
    val d = animator.getAnimationDuration(i).toDouble()
    val t = if (d > 1e-6) animationTime % d else 0.0
    animator.applyAnimation(i, t.toFloat())
  }

  // ---- Node mapping and picking
  // ------------------------------------------------------------------

  private fun mapNodes(loaded: FilamentAsset, index: GltfSceneIndex) {
    val tm = engine.transformManager
    val nameByEntity = HashMap<Int, String>()
    for (name in index.nodeNames) {
      if (name.isNullOrEmpty()) continue
      val ents = loaded.getEntitiesByName(name)
      for (e in ents) {
        if (e != 0) nameByEntity[e] = name
      }
    }
    val childrenOf = { e: Int ->
      val ti = tm.getInstance(e)
      if (ti == 0) {
        IntArray(0)
      } else {
        // TransformManager stores children as an intrusive linked list with push_front order,
        // so reversing restores the original glTF node order.
        tm.getChildren(ti, IntArray(tm.getChildCount(ti))).apply { reverse() }
      }
    }
    // In gltfio AssetLoader, loaded.root has a single child: loaded.instance.root, whose
    // children are the actual glTF scene root nodes.
    val instanceRoot = loaded.instance?.root ?: 0
    val instanceKids = if (instanceRoot != 0) childrenOf(instanceRoot) else IntArray(0)
    val rootKids = if (instanceKids.isNotEmpty()) instanceKids else childrenOf(loaded.root)
    nodeEntities =
      index.matchEntities(rootKids, childrenOf, { nameByEntity[it] ?: loaded.getName(it) })
    for (node in 0 until index.nodeCount) {
      if (nodeEntities[node] == 0) {
        val name = index.nodeNames[node]
        if (!name.isNullOrEmpty()) {
          nodeEntities[node] = loaded.getFirstEntityByName(name)
        }
      }
    }
    entityToNode.clear()
    for ((node, e) in nodeEntities.withIndex()) if (e != 0) entityToNode[e] = node

    val rm = engine.renderableManager
    val matCount = MAX_MATERIALS.coerceAtMost(materialCountOf(index))
    val lists = Array(matCount) { ArrayList<MaterialInstance>() }
    tslGraphsByIndex = Array(matCount) { index.materialTslGraphs.getOrNull(it) }
    tslBuffersByIndex = Array(matCount) { tslGraphsByIndex[it]?.createDefaultBuffer() }
    tslUsesFilamat = BooleanArray(matCount)
    tslElapsedSec = 0f

    val compiledFilamatByMat = arrayOfNulls<MaterialInstance>(matCount)
    for (m in 0 until matCount) {
      val g = tslGraphsByIndex[m] ?: continue
      val compiled =
        TslFilamatBridge.compileOrLoadMaterial(
          context = appContext,
          engine = engine,
          graph = g,
          isTransparent = index.materialAlphaBlend.getOrElse(m) { false },
          doubleSided = index.materialDoubleSided.getOrElse(m) { false },
          baseColor = index.materialBaseColors.getOrElse(m) { floatArrayOf(1f, 1f, 1f, 1f) },
          emissive = index.materialEmissive.getOrElse(m) { floatArrayOf(0f, 0f, 0f) },
          roughness = index.materialRoughness.getOrElse(m) { 0.5f },
          metallic = index.materialMetallic.getOrElse(m) { 0f },
        )
      if (compiled != null) {
        ownedTslMaterials.add(compiled)
        val mi = compiled.createInstance()
        ownedTslInstances.add(mi)
        tslBuffersByIndex[m]?.let { TslFilamatBridge.bindUniformBuffer(mi, it) }
        compiledFilamatByMat[m] = mi
        tslUsesFilamat[m] = true
      }
    }

    for (node in 0 until index.nodeCount) {
      val ri = rm.getInstance(nodeEntities[node].takeIf { it != 0 } ?: continue)
      if (ri == 0) continue
      rm.setCastShadows(ri, index.nodeCastShadow[node])
      rm.setReceiveShadows(ri, index.nodeReceiveShadow[node])
      val mats = index.materialsOfNode(node)
      for (p in 0 until minOf(rm.getPrimitiveCount(ri), mats.size)) {
        val m = mats[p]
        if (m in lists.indices) {
          val overrideMi = compiledFilamatByMat[m]
          if (overrideMi != null) {
            rm.setMaterialInstanceAt(ri, p, overrideMi)
            if (lists[m].none { it === overrideMi }) lists[m].add(overrideMi)
          } else {
            val mi = rm.getMaterialInstanceAt(ri, p)
            if (lists[m].none { it === mi }) lists[m].add(mi)
          }
        }
      }
    }
    @Suppress("UNCHECKED_CAST")
    materialInstances = lists as Array<MutableList<MaterialInstance>>
    for (m in 0 until minOf(materialInstances.size, index.materialBaseColors.size)) {
      val buf = tslBuffersByIndex.getOrNull(m)
      if (buf != null) {
        applyTslBufferToMaterial(m, buf)
      } else {
        setMaterialFactors(
          materialIndex = m,
          baseColorFactor = index.materialBaseColors[m],
          emissiveFactor = index.materialEmissive[m],
          metallicFactor = index.materialMetallic[m],
          roughnessFactor = index.materialRoughness[m],
        )
      }
    }

    val lm = engine.lightManager
    val shadowLights = index.punctualLights.filter { it.shadow?.cast == true }.take(4)
    val sunInstance = lm.getInstance(sunEntity)
    if (sunInstance != 0) {
      lm.setShadowCaster(sunInstance, shadowLights.isEmpty())
    }
    for (pl in index.punctualLights) {
      val entity = nodeEntities.getOrElse(pl.nodeIndex) { 0 }
      if (entity == 0) continue
      val li = lm.getInstance(entity)
      if (li == 0) continue
      val sh = pl.shadow
      val isCaster = sh?.cast == true && shadowLights.any { it.nodeIndex == pl.nodeIndex }
      lm.setShadowCaster(li, isCaster)
      if (isCaster && sh != null) {
        lm.setShadowOptions(
          li,
          LightManager.ShadowOptions().apply {
            mapSize = sh.mapSize.coerceIn(256, 2048)
            constantBias = kotlin.math.abs(sh.bias).coerceIn(0.0001f, 0.05f)
            normalBias = sh.normalBias.coerceIn(0f, 2f)
          },
        )
      }
    }
  }

  private fun materialCountOf(index: GltfSceneIndex): Int =
    maxOf(
      index.materialBaseColors.size,
      (index.meshPrimitiveMaterials.maxOfOrNull { mats -> mats.maxOrNull() ?: -1 } ?: -1) + 1,
    )

  /** Nearest glTF node owning [entity] (the entity itself or an ancestor), or `-1`. */
  private fun nodeOfEntity(entity: Int): Int {
    val tm = engine.transformManager
    var e = entity
    var depth = 0
    while (e != 0 && depth < MAX_DEPTH) {
      entityToNode[e]?.let {
        return it
      }
      val ti = tm.getInstance(e)
      if (ti == 0) return -1
      e = tm.getParent(ti)
      depth++
    }
    return -1
  }

  private fun pick(xPx: Float, yPx: Float, onResult: (ThreeLivePick?) -> Unit) {
    if (asset == null || swapChain == null) {
      onResult(null)
      return
    }
    // Filament's viewport origin is bottom-left.
    val x = xPx.toInt().coerceIn(0, viewportWidth - 1)
    val y = (viewportHeight - 1 - yPx.toInt()).coerceIn(0, viewportHeight - 1)
    filamentView.pick(x, y, mainHandler) { result ->
      if (!disposed) {
        val node = nodeOfEntity(result.renderable)
        val instance = if (node < 0) instanceOfEntity(result.renderable) else -1
        onResult(
          if (node < 0 && instance < 0) {
            null
          } else {
            ThreeLivePick(node, hitPointOnBounds(xPx, yPx, result.renderable), instance)
          }
        )
      }
    }
  }

  /** Approximate world hit point: where the tap ray enters the renderable's world bounds. */
  private fun hitPointOnBounds(xPx: Float, yPx: Float, entity: Int): FloatArray? {
    val origin = DoubleArray(3)
    val dir = DoubleArray(3)
    ray(xPx, yPx, origin, dir)
    val box = worldBounds(entity) ?: return null
    val t = rayBoxEntry(origin, dir, box) ?: return null
    return floatArrayOf(
      (origin[0] + dir[0] * t).toFloat(),
      (origin[1] + dir[1] * t).toFloat(),
      (origin[2] + dir[2] * t).toFloat(),
    )
  }

  /** Synchronous approximate raycast against renderable world bounds (for pointer capture). */
  private fun raycastBounds(origin: DoubleArray, dir: DoubleArray): ThreeLivePick? {
    var best = Double.POSITIVE_INFINITY
    var bestNode = -1
    for ((entity, node) in entityToNode) {
      val box = worldBounds(entity) ?: continue
      val t = rayBoxEntry(origin, dir, box) ?: continue
      if (t < best) {
        best = t
        bestNode = node
      }
    }
    if (bestNode < 0) return null
    return ThreeLivePick(
      bestNode,
      floatArrayOf(
        (origin[0] + dir[0] * best).toFloat(),
        (origin[1] + dir[1] * best).toFloat(),
        (origin[2] + dir[2] * best).toFloat(),
      ),
    )
  }

  /** World AABB (min xyz, max xyz) of a visible renderable entity, or `null`. */
  private fun worldBounds(entity: Int): DoubleArray? {
    val rm = engine.renderableManager
    val ri = rm.getInstance(entity)
    if (ri == 0 || entity in hiddenEntities) return null
    val tm = engine.transformManager
    val ti = tm.getInstance(entity)
    if (ti == 0) return null
    val box = rm.getAxisAlignedBoundingBox(ri, Box())
    val world = tm.getWorldTransform(ti, FloatArray(16))
    val c = box.center
    val h = box.halfExtent
    val out =
      doubleArrayOf(
        Double.MAX_VALUE,
        Double.MAX_VALUE,
        Double.MAX_VALUE,
        -Double.MAX_VALUE,
        -Double.MAX_VALUE,
        -Double.MAX_VALUE,
      )
    for (corner in 0 until 8) {
      val lx = c[0] + if (corner and 1 == 0) -h[0] else h[0]
      val ly = c[1] + if (corner and 2 == 0) -h[1] else h[1]
      val lz = c[2] + if (corner and 4 == 0) -h[2] else h[2]
      for (k in 0 until 3) {
        val w = (world[k] * lx + world[4 + k] * ly + world[8 + k] * lz + world[12 + k]).toDouble()
        out[k] = minOf(out[k], w)
        out[3 + k] = maxOf(out[3 + k], w)
      }
    }
    return out
  }

  private fun ray(xPx: Float, yPx: Float, origin: DoubleArray, dir: DoubleArray) {
    val ndcX = 2.0 * xPx / viewportWidth - 1.0
    val ndcY = 1.0 - 2.0 * yPx / viewportHeight
    orbit.viewportRay(ndcX, ndcY, viewportWidth.toDouble() / viewportHeight, origin, dir)
  }

  private fun pointerAt(xPx: Float, yPx: Float): ThreeLivePointer {
    val origin = DoubleArray(3)
    val dir = DoubleArray(3)
    ray(xPx, yPx, origin, dir)
    return ThreeLivePointer(origin, dir, raycastBounds(origin, dir))
  }

  // ---- Dynamic meshes ---------------------------------------------------------------------------

  private class DynamicMesh(val entity: Int, val material: MaterialInstance) {
    var vertexBuffer: VertexBuffer? = null
    var indexBuffer: IndexBuffer? = null
  }

  /**
   * The unlit material used for dynamic meshes: gltfio's own unlit ubershader instance, taken from
   * a one-triangle template asset so every sampler and parameter is initialized by gltfio.
   */
  private fun dynamicMaterial(): MaterialInstance? {
    templateMaterial?.let {
      return it
    }
    val template = assetLoader.createAsset(DynamicMeshTemplate.glb()) ?: return null
    resourceLoader.loadResources(template)
    template.releaseSourceData()
    templateAsset = template
    templateMaterial = template.instance.materialInstances.firstOrNull()
    return templateMaterial
  }

  /**
   * Unlit, alpha-blended material for Gaussian splats. Loads the compiled `materials/splat.filamat`
   * GPU billboard material when packaged in assets, falling back to
   * `DynamicMeshTemplate.splatGlb()`
   * + a 64x64 radial Gaussian falloff `baseColorMap` texture otherwise.
   */
  private fun splatMaterial(): MaterialInstance? {
    splatTemplateMaterial?.let {
      return it
    }
    if (hasFilamatAsset) {
      try {
        val bytes = appContext.assets.open(SPLAT_FILAMAT_ASSET).use { it.readBytes() }
        val buf =
          ByteBuffer.allocateDirect(bytes.size).order(ByteOrder.nativeOrder()).apply {
            put(bytes)
            rewind()
          }
        val mat = Material.Builder().payload(buf, buf.remaining()).build(engine)
        val mi = mat.createInstance()
        if (mat.hasParameter("gpuBillboard")) {
          mi.setParameter("gpuBillboard", 1.0f)
        }
        mi.setDepthWrite(false)
        compiledSplatMaterial = mat
        splatTemplateMaterial = mi
        return mi
      } catch (e: Throwable) {
        // Fall back to the ubershader template if the asset cannot be loaded.
      }
    }
    val template = assetLoader.createAsset(DynamicMeshTemplate.splatGlb()) ?: return null
    resourceLoader.loadResources(template)
    template.releaseSourceData()
    val mi = template.instance.materialInstances.firstOrNull() ?: return null
    val texSize = 64
    val tex =
      Texture.Builder()
        .width(texSize)
        .height(texSize)
        .levels(1)
        .sampler(Texture.Sampler.SAMPLER_2D)
        .format(Texture.InternalFormat.RGBA8)
        .build(engine)
    tex.setImage(
      engine,
      0,
      Texture.PixelBufferDescriptor(
        SplatParser.gaussianFalloffRgba(texSize),
        Texture.Format.RGBA,
        Texture.Type.UBYTE,
      ),
    )
    if (mi.material.hasParameter("baseColorMap")) {
      val sampler =
        TextureSampler(
          TextureSampler.MinFilter.LINEAR,
          TextureSampler.MagFilter.LINEAR,
          TextureSampler.WrapMode.CLAMP_TO_EDGE,
        )
      mi.setParameter("baseColorMap", tex, sampler)
    }
    mi.setDepthWrite(false)
    splatTemplateAsset = template
    splatTemplateMaterial = mi
    gaussianTexture = tex
    return mi
  }

  private fun uploadSplatGeometry(
    mesh: DynamicMesh,
    positions: FloatArray,
    uvs: FloatArray,
    colors: ByteArray,
    indices: IntArray,
    create: Boolean,
  ): Boolean {
    val vertexCount = positions.size / 3
    val indexCount = indices.size - indices.size % 3
    if (vertexCount == 0 || indexCount == 0 || vertexCount > MAX_SPLAT_VERTICES) return false
    if (uvs.size < vertexCount * 2 || colors.size < vertexCount * 4) return false
    if (indices.any { it < 0 || it >= vertexCount }) return false

    val vb =
      VertexBuffer.Builder()
        .vertexCount(vertexCount)
        .bufferCount(3)
        .attribute(
          VertexBuffer.VertexAttribute.POSITION,
          0,
          VertexBuffer.AttributeType.FLOAT3,
          0,
          12,
        )
        .attribute(VertexBuffer.VertexAttribute.UV0, 1, VertexBuffer.AttributeType.FLOAT2, 0, 8)
        .attribute(VertexBuffer.VertexAttribute.COLOR, 2, VertexBuffer.AttributeType.UBYTE4, 0, 4)
        .normalized(VertexBuffer.VertexAttribute.COLOR)
        .build(engine)
    vb.setBufferAt(engine, 0, floatBuffer(positions, vertexCount * 3))
    vb.setBufferAt(engine, 1, floatBuffer(uvs, vertexCount * 2))
    val cbuf = ByteBuffer.allocateDirect(vertexCount * 4).order(ByteOrder.nativeOrder())
    cbuf.put(colors, 0, vertexCount * 4).rewind()
    vb.setBufferAt(engine, 2, cbuf)
    val ib =
      IndexBuffer.Builder()
        .indexCount(indexCount)
        .bufferType(IndexBuffer.Builder.IndexType.UINT)
        .build(engine)
    val ibuf = ByteBuffer.allocateDirect(indexCount * 4).order(ByteOrder.nativeOrder())
    ibuf.asIntBuffer().put(indices, 0, indexCount)
    ib.setBuffer(engine, ibuf)

    val bounds = boundsOf(positions, vertexCount)
    val rm = engine.renderableManager
    if (create) {
      RenderableManager.Builder(1)
        .boundingBox(bounds)
        .geometry(0, RenderableManager.PrimitiveType.TRIANGLES, vb, ib, 0, indexCount)
        .material(0, mesh.material)
        .culling(false)
        .castShadows(false)
        .receiveShadows(false)
        .priority(7)
        .build(engine, mesh.entity)
    } else {
      val ri = rm.getInstance(mesh.entity)
      rm.setGeometryAt(ri, 0, RenderableManager.PrimitiveType.TRIANGLES, vb, ib, 0, indexCount)
      rm.setAxisAlignedBoundingBox(ri, bounds)
    }
    mesh.vertexBuffer?.let { engine.destroyVertexBuffer(it) }
    mesh.indexBuffer?.let { engine.destroyIndexBuffer(it) }
    mesh.vertexBuffer = vb
    mesh.indexBuffer = ib
    return true
  }

  private fun uploadGeometry(
    mesh: DynamicMesh,
    positions: FloatArray,
    indices: IntArray,
    create: Boolean,
  ): Boolean {
    val vertexCount = positions.size / 3
    val indexCount = indices.size - indices.size % 3
    if (vertexCount == 0 || indexCount == 0 || vertexCount > MAX_DYNAMIC_VERTICES) return false
    if (indices.any { it < 0 || it >= vertexCount }) return false

    val vb =
      VertexBuffer.Builder()
        .vertexCount(vertexCount)
        .bufferCount(3)
        .attribute(
          VertexBuffer.VertexAttribute.POSITION,
          0,
          VertexBuffer.AttributeType.FLOAT3,
          0,
          12,
        )
        .attribute(VertexBuffer.VertexAttribute.UV0, 1, VertexBuffer.AttributeType.FLOAT2, 0, 8)
        .attribute(VertexBuffer.VertexAttribute.COLOR, 2, VertexBuffer.AttributeType.FLOAT4, 0, 16)
        .build(engine)
    vb.setBufferAt(engine, 0, floatBuffer(positions, vertexCount * 3))
    vb.setBufferAt(engine, 1, floatBuffer(FloatArray(vertexCount * 2), vertexCount * 2))
    vb.setBufferAt(engine, 2, floatBuffer(FloatArray(vertexCount * 4) { 1f }, vertexCount * 4))
    val ib =
      IndexBuffer.Builder()
        .indexCount(indexCount)
        .bufferType(IndexBuffer.Builder.IndexType.UINT)
        .build(engine)
    val ibuf = ByteBuffer.allocateDirect(indexCount * 4).order(ByteOrder.nativeOrder())
    ibuf.asIntBuffer().put(indices, 0, indexCount)
    ib.setBuffer(engine, ibuf)

    val bounds = boundsOf(positions, vertexCount)
    val rm = engine.renderableManager
    if (create) {
      RenderableManager.Builder(1)
        .boundingBox(bounds)
        .geometry(0, RenderableManager.PrimitiveType.TRIANGLES, vb, ib, 0, indexCount)
        .material(0, mesh.material)
        .culling(false)
        .castShadows(false)
        .build(engine, mesh.entity)
    } else {
      val ri = rm.getInstance(mesh.entity)
      rm.setGeometryAt(ri, 0, RenderableManager.PrimitiveType.TRIANGLES, vb, ib, 0, indexCount)
      rm.setAxisAlignedBoundingBox(ri, bounds)
    }
    mesh.vertexBuffer?.let { engine.destroyVertexBuffer(it) }
    mesh.indexBuffer?.let { engine.destroyIndexBuffer(it) }
    mesh.vertexBuffer = vb
    mesh.indexBuffer = ib
    return true
  }

  private fun destroyDynamicMesh(mesh: DynamicMesh) {
    scene.removeEntity(mesh.entity)
    engine.renderableManager.destroy(mesh.entity)
    engine.transformManager.destroy(mesh.entity)
    EntityManager.get().destroy(mesh.entity)
    mesh.vertexBuffer?.let { engine.destroyVertexBuffer(it) }
    mesh.indexBuffer?.let { engine.destroyIndexBuffer(it) }
    engine.destroyMaterialInstance(mesh.material)
  }

  private fun clearDynamicMeshes() {
    for (mesh in dynamicMeshes.values) destroyDynamicMesh(mesh)
    dynamicMeshes.clear()
  }

  private fun destroyAsset() {
    restoreAllFlashes()
    for (inst in simInstances.values + freeSimInstances.values.flatten()) {
      scene.removeEntities(inst.subtree)
    }
    simInstances.clear()
    freeSimInstances.clear()
    instancedAsset = false
    asset?.let {
      scene.removeEntities(it.entities)
      resourceLoader.evictResourceData()
      assetLoader.destroyAsset(it)
    }
    for (mi in ownedTslInstances) {
      try {
        engine.destroyMaterialInstance(mi)
      } catch (_: Throwable) {}
    }
    ownedTslInstances.clear()
    for (m in ownedTslMaterials) {
      try {
        engine.destroyMaterial(m)
      } catch (_: Throwable) {}
    }
    ownedTslMaterials.clear()
    tslGraphsByIndex = emptyArray()
    tslBuffersByIndex = emptyArray()
    tslUsesFilamat = BooleanArray(0)
    val sunInstance = engine.lightManager.getInstance(sunEntity)
    if (sunInstance != 0) {
      engine.lightManager.setShadowCaster(sunInstance, true)
    }
    asset = null
    sceneIndex = null
    nodeEntities = IntArray(0)
    entityToNode.clear()
    hiddenEntities.clear()
    materialInstances = emptyArray()
  }

  // ---- Touch input -----------------------------------------------------------------------------

  /** Orbit drag, pinch zoom, tap pick, long press, and pointer capture for spatial features. */
  private inner class TouchHandler(context: Context) : View.OnTouchListener {
    private var lastX = 0f
    private var lastY = 0f
    private var captured = false
    private var longPressPick: ThreeLivePick? = null

    private val scale =
      ScaleGestureDetector(
        context,
        object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
          override fun onScale(detector: ScaleGestureDetector): Boolean {
            orbit.pinch(detector.scaleFactor.toDouble(), SystemClock.uptimeMillis())
            return true
          }
        },
      )

    private val gestures =
      GestureDetector(
        context,
        object : GestureDetector.SimpleOnGestureListener() {
          override fun onSingleTapUp(e: MotionEvent): Boolean {
            if (captured) return false
            orbit.touch(SystemClock.uptimeMillis())
            pick(e.x, e.y) { hit -> hit?.let { listener?.onPick(it) } }
            return true
          }

          override fun onLongPress(e: MotionEvent) {
            if (captured) return
            pick(e.x, e.y) { hit ->
              if (hit != null) {
                longPressPick = hit
                listener?.onLongPress(hit, true)
              }
            }
          }
        },
      )

    override fun onTouch(v: View, event: MotionEvent): Boolean {
      if (disposed) return false
      scale.onTouchEvent(event)
      gestures.onTouchEvent(event)
      when (event.actionMasked) {
        MotionEvent.ACTION_DOWN -> {
          pointerDown = true
          lastX = event.x
          lastY = event.y
          captured = listener?.onPointerDown(pointerAt(event.x, event.y)) == true
        }
        MotionEvent.ACTION_POINTER_DOWN -> {
          if (captured) {
            listener?.onPointerUp(pointerAt(event.x, event.y))
            captured = false
          }
        }
        MotionEvent.ACTION_MOVE -> {
          if (captured) {
            listener?.onPointerMove(pointerAt(event.x, event.y))
          } else if (event.pointerCount == 1 && !scale.isInProgress) {
            orbit.drag(
              (event.x - lastX).toDouble(),
              (event.y - lastY).toDouble(),
              SystemClock.uptimeMillis(),
            )
          }
          lastX = event.x
          lastY = event.y
        }
        MotionEvent.ACTION_UP,
        MotionEvent.ACTION_CANCEL -> {
          if (captured) listener?.onPointerUp(pointerAt(event.x, event.y))
          captured = false
          pointerDown = false
          longPressPick?.let { listener?.onLongPress(it, false) }
          longPressPick = null
          orbit.touch(SystemClock.uptimeMillis())
        }
      }
      return true
    }
  }

  companion object {
    private const val SUN_LUX = 90_000f
    private const val FILL_LUX = 28_000f
    private const val AMBIENT_LUX = 38_400f
    private const val STUDIO_METALLIC_SCALE = 0.38f
    private const val STUDIO_CUBEMAP_SIZE = 32
    private const val STUDIO_CUBEMAP_LEVELS = 6
    private const val VISIBLE_LAYER = 0x01
    private const val MAX_DEPTH = 256
    private const val MAX_SUBTREE = 4096
    /** Matches `XRSimWorld.MAX_INSTANCES`. */
    private const val MAX_SIM_INSTANCES = 128
    /** Linear emissive used for the 120 ms `xr-live-sim` hit flash (web tints toward red). */
    private val FLASH_EMISSIVE = floatArrayOf(1.0f, 0.25f, 0.25f)
    private const val MAX_MATERIALS = 4096
    private const val MAX_DYNAMIC_VERTICES = 1_000_000
    private const val MAX_SPLAT_VERTICES = SplatParser.MAX_SPLATS * 4
    internal const val SPLAT_FILAMAT_ASSET = "materials/splat.filamat"

    // 2-band Spherical Harmonics matching three-view.ts's uAmbientColor + envDiffuse * 0.5
    // sky-to-ground hemisphere gradient in linear space (band 0 L00, band 1 L1-1/Y, L10/Z, L11/X).
    private val STUDIO_IRRADIANCE_SH =
      floatArrayOf(0.20f, 0.21f, 0.23f, 0.08f, 0.085f, 0.095f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f)

    private const val JPEG_QUALITY = 60

    /** Converts an sRGB channel in `[0, 1]` to linear RGB (IEC 61966-2-1). */
    internal fun srgbToLinear(c: Float): Float {
      if (!c.isFinite()) return 0f
      val v = c.coerceIn(0f, 1f)
      return if (v <= 0.04045f) {
        v / 12.92f
      } else {
        Math.pow(((v + 0.055) / 1.055), 2.4).toFloat()
      }
    }

    /** Converts a linear RGB channel in `[0, 1]` to sRGB (IEC 61966-2-1). */
    internal fun linearToSrgb(c: Float): Float {
      if (!c.isFinite()) return 0f
      val v = c.coerceIn(0f, 1f)
      return if (v <= 0.0031308f) {
        v * 12.92f
      } else {
        (1.055 * Math.pow(v.toDouble(), 1.0 / 2.4) - 0.055).toFloat()
      }
    }

    /**
     * Evaluates the Khronos PBR Neutral tone mapper (`ToneMapper.PBRNeutralToneMapper`) in linear
     * RGB space.
     */
    internal fun pbrNeutralToneMap(
      r: Float,
      g: Float,
      b: Float,
      out: FloatArray = FloatArray(3),
    ): FloatArray {
      val startCompression = 0.8f - 0.04f
      val desaturation = 0.15f
      val x = minOf(r, g, b)
      val offset = if (x < 0.08f) x - 6.25f * x * x else 0.04f
      var cR = r - offset
      var cG = g - offset
      var cB = b - offset
      val peak = maxOf(cR, cG, cB)
      if (peak < startCompression) {
        out[0] = cR
        out[1] = cG
        out[2] = cB
        return out
      }
      val d = 1f - startCompression
      val newPeak = 1f - (d * d) / (peak + d - startCompression)
      val scale = newPeak / peak
      cR *= scale
      cG *= scale
      cB *= scale
      val gMix = 1f - 1f / (desaturation * (peak - newPeak) + 1f)
      val oneMinusG = 1f - gMix
      out[0] = cR * oneMinusG + newPeak * gMix
      out[1] = cG * oneMinusG + newPeak * gMix
      out[2] = cB * oneMinusG + newPeak * gMix
      return out
    }

    /**
     * Converts a target display sRGB color in `[0, 1]` to the pre-tonemapped linear HDR clear color
     * expected by `Renderer.ClearOptions.clearColor` when `ColorGrading` uses
     * `ToneMapper.PBRNeutralToneMapper()`.
     *
     * Because Filament runs its full-frame color-grading pass (PBR Neutral tone mapping + linear to
     * sRGB OETF) over the cleared background buffer, passing raw `srgbToLinear(c)` causes light
     * backgrounds (such as `#f8fafc` where linear channels exceed `0.76`) to be compressed by the
     * shoulder roll-off and darkened by ~5%. Inverting the PBR Neutral curve ensures the final
     * post-tonemapped sRGB pixels match Web's CSS/WebGL background color.
     */
    internal fun srgbToPbrNeutralClearLinear(
      rSrgb: Float,
      gSrgb: Float,
      bSrgb: Float,
      out: FloatArray = FloatArray(3),
    ): FloatArray {
      var yR = srgbToLinear(rSrgb)
      var yG = srgbToLinear(gSrgb)
      var yB = srgbToLinear(bSrgb)

      val startCompression = 0.8f - 0.04f
      val d = 1f - startCompression
      val desaturation = 0.15f

      val rawPeak = maxOf(yR, yG, yB)
      val cR: Float
      val cG: Float
      val cB: Float
      if (rawPeak >= startCompression) {
        val newPeak = rawPeak.coerceAtMost(0.9995f)
        if (rawPeak > newPeak) {
          val clampScale = newPeak / rawPeak
          yR *= clampScale
          yG *= clampScale
          yB *= clampScale
        }
        val peak = startCompression - d + (d * d) / (1f - newPeak)
        val g = 1f - 1f / (desaturation * (peak - newPeak) + 1f)
        val invOneMinusG = 1f / (1f - g)
        val scale = peak / newPeak
        cR = (((yR - g * newPeak) * invOneMinusG) * scale).coerceAtLeast(0f)
        cG = (((yG - g * newPeak) * invOneMinusG) * scale).coerceAtLeast(0f)
        cB = (((yB - g * newPeak) * invOneMinusG) * scale).coerceAtLeast(0f)
      } else {
        cR = yR
        cG = yG
        cB = yB
      }

      val xPrime = minOf(cR, cG, cB).coerceAtLeast(0f)
      val offset =
        if (xPrime >= 0.04f) {
          0.04f
        } else {
          0.4f * Math.sqrt(xPrime.toDouble()).toFloat() - xPrime
        }
      out[0] = cR + offset
      out[1] = cG + offset
      out[2] = cB + offset
      return out
    }

    private val TONE_MAPPING_MODES = setOf("neutral", "aces", "agx", "reinhard", "none")

    /**
     * `ToneMapper.Generic(contrast, midGrayIn, midGrayOut, hdrMax)` parameters approximating
     * Reinhard `x / (1 + x)` (web's `reinhard`). With contrast 1, Filament's curve is
     * `outputScale * x / (x + inputScale)`; mapping mid-gray 0.18 to 0.18 / 1.18 with a large
     * `hdrMax` gives `inputScale ≈ outputScale ≈ 1.001`, within 0.001 of Reinhard. (`hdrMax = 1`
     * with `midGrayIn = midGrayOut = 1` makes Filament divide 0 by 0 and renders NaN.)
     */
    internal val REINHARD_GENERIC_PARAMS = floatArrayOf(1.0f, 0.18f, 0.18f / 1.18f, 1000f)

    /** Lowercases and trims [mode]; unknown values fall back to `"neutral"` (matches web). */
    internal fun normalizeToneMappingMode(mode: String): String {
      val m = mode.trim().lowercase()
      return if (m in TONE_MAPPING_MODES) m else "neutral"
    }

    internal fun toneMapperKindFor(mode: String): ToneMapperKind =
      when (normalizeToneMappingMode(mode)) {
        // Unboosted ACES matches web's Narkowicz fit (`ACESLegacy` adds a 1/0.6 brightness boost).
        "aces" -> ToneMapperKind.ACES
        "agx" -> ToneMapperKind.AGX
        "reinhard" -> ToneMapperKind.GENERIC_REINHARD
        "none" -> ToneMapperKind.LINEAR
        else -> ToneMapperKind.PBR_NEUTRAL
      }

    /** Builds the Filament [ToneMapper] for a tone-mapping mode (needs the native library). */
    internal fun toneMapperFor(mode: String): ToneMapper =
      when (toneMapperKindFor(mode)) {
        ToneMapperKind.ACES -> ToneMapper.ACES()
        ToneMapperKind.AGX -> ToneMapper.Agx()
        ToneMapperKind.GENERIC_REINHARD ->
          REINHARD_GENERIC_PARAMS.let { ToneMapper.Generic(it[0], it[1], it[2], it[3]) }
        ToneMapperKind.LINEAR -> ToneMapper.Linear()
        ToneMapperKind.PBR_NEUTRAL -> ToneMapper.PBRNeutralToneMapper()
      }

    /**
     * Pre-tonemapped linear clear color that the tone mapper for [mode] maps back to the display
     * sRGB color `(rSrgb, gSrgb, bSrgb)`. PBR Neutral and Reinhard are inverted exactly; `none` is
     * plain sRGB to linear; ACES and AgX have no cheap inverse and use sRGB to linear as an
     * approximation.
     */
    internal fun clearLinearFor(
      mode: String,
      rSrgb: Float,
      gSrgb: Float,
      bSrgb: Float,
      out: FloatArray = FloatArray(3),
    ): FloatArray {
      when (toneMapperKindFor(mode)) {
        ToneMapperKind.PBR_NEUTRAL -> return srgbToPbrNeutralClearLinear(rSrgb, gSrgb, bSrgb, out)
        ToneMapperKind.GENERIC_REINHARD -> {
          // Inverse of y = x / (1 + x), capped so near-white stays finite.
          fun inv(c: Float): Float {
            val y = srgbToLinear(c).coerceAtMost(0.999f)
            return y / (1f - y)
          }
          out[0] = inv(rSrgb)
          out[1] = inv(gSrgb)
          out[2] = inv(bSrgb)
        }
        else -> {
          out[0] = srgbToLinear(rSrgb)
          out[1] = srgbToLinear(gSrgb)
          out[2] = srgbToLinear(bSrgb)
        }
      }
      return out
    }

    /**
     * Calibrates glTF `metallicFactor` so high-metalness materials retain diffuse body color
     * matching Web's shader (`directLight += (base.rgb * NdotL * 0.75 + spec)`), while still
     * exhibiting crisp specular reflections from the procedural studio cubemap.
     */
    internal fun effectiveMetallic(metallic: Float): Float {
      if (!metallic.isFinite()) return 0f
      return (metallic.coerceIn(0f, 1f) * STUDIO_METALLIC_SCALE).coerceIn(0f, 1f)
    }

    /** Converts a non-negative finite float to IEEE 754 binary16 (half-precision float) bits. */
    internal fun floatToHalf(f: Float): Short {
      if (!f.isFinite() || f <= 0f) return 0
      val bits = java.lang.Float.floatToRawIntBits(f)
      val exp = ((bits ushr 23) and 0xFF) - 127 + 15
      val mant = bits and 0x7FFFFF
      return when {
        exp <= 0 -> 0
        exp >= 31 -> ((30 shl 10) or 0x3FF).toShort()
        else -> ((exp shl 10) or (mant ushr 13)).toShort()
      }
    }

    /**
     * Evaluates the procedural 3-light studio environment radiance from `three-view.ts`
     * (`getStudioRadiance(R, roughness)`) in linear RGB for reflection direction `(rx, ry, rz)`.
     */
    internal fun studioRadianceLinear(
      rx: Float,
      ry: Float,
      rz: Float,
      roughness: Float,
      out: FloatArray,
    ): FloatArray {
      val len = Math.sqrt((rx * rx + ry * ry + rz * rz).toDouble()).toFloat().coerceAtLeast(1e-6f)
      val dx = rx / len
      val dy = ry / len
      val dz = rz / len
      val r = roughness.coerceIn(0f, 1f)

      // Key lobe: normalize(0.0, 1.0, 0.35)
      val kLen = Math.sqrt(1.0 + 0.35 * 0.35).toFloat()
      val kDot = maxOf(0f, dy * (1f / kLen) + dz * (0.35f / kLen))
      val kExp = 96f + (1.5f - 96f) * r
      val kAmp = 2.4f + (0.5f - 2.4f) * r
      val ki = Math.pow(kDot.toDouble(), kExp.toDouble()).toFloat() * kAmp

      // Fill lobe: normalize(-0.85, 0.45, -0.35)
      val fLen = Math.sqrt(0.85 * 0.85 + 0.45 * 0.45 + 0.35 * 0.35).toFloat()
      val fDot = maxOf(0f, dx * (-0.85f / fLen) + dy * (0.45f / fLen) + dz * (-0.35f / fLen))
      val fExp = 36f + (1.2f - 36f) * r
      val fAmp = 1.3f + (0.35f - 1.3f) * r
      val fi = Math.pow(fDot.toDouble(), fExp.toDouble()).toFloat() * fAmp

      // Horizon rim
      val rimBase = (1f - Math.abs(dy)).coerceIn(0f, 1f)
      val ri = Math.pow(rimBase.toDouble(), 3.5).toFloat() * (0.55f + (0.22f - 0.55f) * r)

      // Sky-ground gradient in linear RGB
      val t = (dy * 0.5f + 0.5f).coerceIn(0f, 1f)
      val agR = 0.005f + (0.20f - 0.005f) * t
      val agG = 0.005f + (0.215f - 0.005f) * t
      val agB = 0.007f + (0.26f - 0.007f) * t

      out[0] = agR + 1.0f * ki + 0.70f * fi + 0.40f * ri
      out[1] = agG + 0.96f * ki + 0.83f * fi + 0.48f * ri
      out[2] = agB + 0.88f * ki + 1.0f * fi + 0.68f * ri
      return out
    }

    /** Builds a 6-face RGBA16F (`HALF`) cubemap buffer for one mip [size] and [roughness]. */
    internal fun buildStudioCubemapLevelBuffer(size: Int, roughness: Float): ByteBuffer {
      val s = size.coerceAtLeast(1)
      val buf = ByteBuffer.allocateDirect(6 * s * s * 8).order(ByteOrder.nativeOrder())
      val shorts = buf.asShortBuffer()
      val rad = FloatArray(3)
      val oneHalf = floatToHalf(1f)
      for (face in 0 until 6) {
        for (y in 0 until s) {
          val v = 2f * ((y + 0.5f) / s) - 1f
          for (x in 0 until s) {
            val u = 2f * ((x + 0.5f) / s) - 1f
            val rx: Float
            val ry: Float
            val rz: Float
            when (face) {
              0 -> {
                rx = 1f
                ry = -v
                rz = -u
              } // +X
              1 -> {
                rx = -1f
                ry = -v
                rz = u
              } // -X
              2 -> {
                rx = u
                ry = 1f
                rz = v
              } // +Y
              3 -> {
                rx = u
                ry = -1f
                rz = -v
              } // -Y
              4 -> {
                rx = u
                ry = -v
                rz = 1f
              } // +Z
              else -> {
                rx = -u
                ry = -v
                rz = -1f
              } // -Z
            }
            studioRadianceLinear(rx, ry, rz, roughness, rad)
            shorts.put(floatToHalf(rad[0]))
            shorts.put(floatToHalf(rad[1]))
            shorts.put(floatToHalf(rad[2]))
            shorts.put(oneHalf)
          }
        }
      }
      buf.rewind()
      return buf
    }

    /**
     * Computes the byte offsets for each of the 6 cubemap faces at mip [size] (`RGBA` `HALF` = 8
     * bytes/texel).
     */
    internal fun studioCubemapFaceOffsets(size: Int): IntArray {
      val s = size.coerceAtLeast(1)
      val faceBytes = s * s * 8
      return IntArray(6) { face -> face * faceBytes }
    }

    @Suppress("DEPRECATION")
    private fun createStudioReflectionCubemap(engine: Engine): Texture {
      val baseSize = STUDIO_CUBEMAP_SIZE
      val levels = STUDIO_CUBEMAP_LEVELS
      val texture =
        Texture.Builder()
          .width(baseSize)
          .height(baseSize)
          .levels(levels)
          .sampler(Texture.Sampler.SAMPLER_CUBEMAP)
          .format(Texture.InternalFormat.RGBA16F)
          .build(engine)
      for (level in 0 until levels) {
        val size = (baseSize shr level).coerceAtLeast(1)
        val roughness = if (levels > 1) level.toFloat() / (levels - 1).toFloat() else 0f
        val buf = buildStudioCubemapLevelBuffer(size, roughness)
        // Use the cubemap faceOffsets overload (nSetImageCubemap): Filament's 3D region JNI
        // wrapper (nSetImage3D) shifts `height >> level` a second time when computing the
        // PixelBufferDescriptor byte size for `level > 0`, which triggers a `setImage:372`
        // buffer-overflow precondition panic in FTexture::setImage.
        texture.setImage(
          engine,
          level,
          Texture.PixelBufferDescriptor(buf, Texture.Format.RGBA, Texture.Type.HALF),
          studioCubemapFaceOffsets(size),
        )
      }
      return texture
    }

    /** RGBA (bottom-up, as read back from GL) → downscaled, upright JPEG; `null` on failure. */
    private fun encodeJpeg(
      pixels: ByteBuffer,
      w: Int,
      h: Int,
      maxEdge: Int,
      world: FloatArray,
      proj: FloatArray,
    ): CapturedFrame? {
      return try {
        pixels.rewind()
        val src = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        src.copyPixelsFromBuffer(pixels)
        val size = com.google.threelive.gemini.RendererFrameSource.fitWithin(w, h, maxEdge)
        val m = Matrix()
        m.postScale(size[0].toFloat() / w, -size[1].toFloat() / h)
        val upright = Bitmap.createBitmap(src, 0, 0, w, h, m, true)
        val out = ByteArrayOutputStream()
        upright.compress(Bitmap.CompressFormat.JPEG, JPEG_QUALITY, out)
        if (upright !== src) upright.recycle()
        src.recycle()
        CapturedFrame(out.toByteArray(), size[0], size[1], world, proj, System.currentTimeMillis())
      } catch (e: RuntimeException) {
        null
      } catch (e: OutOfMemoryError) {
        null
      }
    }

    private fun floatBuffer(values: FloatArray, count: Int): ByteBuffer {
      val b = ByteBuffer.allocateDirect(count * 4).order(ByteOrder.nativeOrder())
      b.asFloatBuffer().put(values, 0, count)
      return b
    }

    private fun setColor(mi: MaterialInstance, color: FloatArray) {
      if (color.size >= 4 && mi.material.hasParameter("baseColorFactor")) {
        mi.setParameter(
          "baseColorFactor",
          srgbToLinear(color[0]),
          srgbToLinear(color[1]),
          srgbToLinear(color[2]),
          color[3].coerceIn(0f, 1f),
        )
      }
    }

    private fun boundsOf(positions: FloatArray, vertexCount: Int): Box {
      val lo = floatArrayOf(Float.MAX_VALUE, Float.MAX_VALUE, Float.MAX_VALUE)
      val hi = floatArrayOf(-Float.MAX_VALUE, -Float.MAX_VALUE, -Float.MAX_VALUE)
      for (i in 0 until vertexCount) {
        for (k in 0 until 3) {
          val v = positions[i * 3 + k]
          if (v.isFinite()) {
            lo[k] = minOf(lo[k], v)
            hi[k] = maxOf(hi[k], v)
          }
        }
      }
      for (k in 0 until 3) {
        if (lo[k] > hi[k]) {
          lo[k] = 0f
          hi[k] = 0f
        }
      }
      return Box(
        (lo[0] + hi[0]) / 2,
        (lo[1] + hi[1]) / 2,
        (lo[2] + hi[2]) / 2,
        (hi[0] - lo[0]) / 2 + 1e-3f,
        (hi[1] - lo[1]) / 2 + 1e-3f,
        (hi[2] - lo[2]) / 2 + 1e-3f,
      )
    }

    /** Column-major TRS matrix (translation, quaternion xyzw, scale). */
    internal fun composeTrs(
      t: FloatArray,
      q: FloatArray,
      s: FloatArray,
      out: FloatArray,
    ): FloatArray {
      val x = q.getOrElse(0) { 0f }
      val y = q.getOrElse(1) { 0f }
      val z = q.getOrElse(2) { 0f }
      val w = q.getOrElse(3) { 1f }
      val sx = s.getOrElse(0) { 1f }
      val sy = s.getOrElse(1) { 1f }
      val sz = s.getOrElse(2) { 1f }
      out[0] = (1 - 2 * (y * y + z * z)) * sx
      out[1] = (2 * (x * y + z * w)) * sx
      out[2] = (2 * (x * z - y * w)) * sx
      out[3] = 0f
      out[4] = (2 * (x * y - z * w)) * sy
      out[5] = (1 - 2 * (x * x + z * z)) * sy
      out[6] = (2 * (y * z + x * w)) * sy
      out[7] = 0f
      out[8] = (2 * (x * z + y * w)) * sz
      out[9] = (2 * (y * z - x * w)) * sz
      out[10] = (1 - 2 * (x * x + y * y)) * sz
      out[11] = 0f
      out[12] = t.getOrElse(0) { 0f }
      out[13] = t.getOrElse(1) { 0f }
      out[14] = t.getOrElse(2) { 0f }
      out[15] = 1f
      return out
    }

    /** Slab test: distance along the ray to where it enters [box] (min xyz, max xyz), or `null`. */
    internal fun rayBoxEntry(origin: DoubleArray, dir: DoubleArray, box: DoubleArray): Double? {
      var tMin = 0.0
      var tMax = Double.POSITIVE_INFINITY
      for (k in 0 until 3) {
        val d = dir[k]
        if (Math.abs(d) < 1e-12) {
          if (origin[k] < box[k] || origin[k] > box[3 + k]) return null
        } else {
          var t1 = (box[k] - origin[k]) / d
          var t2 = (box[3 + k] - origin[k]) / d
          if (t1 > t2) {
            val tmp = t1
            t1 = t2
            t2 = tmp
          }
          tMin = maxOf(tMin, t1)
          tMax = minOf(tMax, t2)
          if (tMin > tMax) return null
        }
      }
      return tMin
    }
  }
}

/** Filament tone mapper selected for each normalized tone-mapping mode. */
internal enum class ToneMapperKind {
  PBR_NEUTRAL,
  ACES,
  AGX,
  GENERIC_REINHARD,
  LINEAR,
}

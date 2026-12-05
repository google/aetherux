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

// A screen that uses every family of Aether-only API the way `docs/authoring_compose.md` and
// `docs/llms-compose.txt` teach it, next to wildcard stock Compose imports. Compiled by
// `:aether_api_typecheck` against real AndroidX Compose: a stub signature that drifts from the
// documented form, or that is ambiguous with a stock Compose overload, fails the build.

package demo.compose

import android.net.Uri
import android.webkit.WebView
import androidx.compose.animation.core.*
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.*
import androidx.compose.ui.viewinterop.AndroidView
import androidx.media3.common.*
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.ui.PlayerView
import androidx.media3.ui.compose.PlayerSurface
import com.google.aetherux.*
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning

@Screen(title = "Counter", description = "Interactive counter screen", offline = "eager")
@McpApp(
  uri = "ui://demo/counter",
  prefersBorder = true,
  csp = McpAppCsp(connectDomains = ["api.example.com"]),
)
@Composable
fun AetherApiSampleScreen() {
  var count by remember { mutableIntStateOf(0) }
  var city by rememberSessionState("city", "Paris")
  var pendingSelection by rememberSessionState<String>("pending_selection")
  var units by rememberStorageState("units", "metric")
  var favorites by rememberPersistentState("favorites", listOf<String>())
  val theme = rememberSystemState("theme")
  val sys = LocalAetherSys.current
  val (feed, feedMeta) = rememberQuery("feed", "/api/feed.json", staleTimeMs = 60_000)
  val (product, updateProduct, removeProduct) = rememberEntity("product", "item_1")
  val (rows, setMeta) =
    rememberEntitySet("items", "/api/items.json", entityType = "product", staleTimeMs = 300_000)
  val guest = rememberMcpApp()
  val auth = rememberAuth()
  val video = rememberVideo("intro_video")
  val context = LocalContext.current
  val exoPlayer = remember {
    ExoPlayer.Builder(context).build().apply {
      setMediaItem(
        MediaItem.Builder()
          .setUri("https://example.com/clip.mp4")
          .setMediaMetadata(
            MediaMetadata.Builder()
              .setTitle("Clip")
              .setArtist("Aether")
              .setArtworkUri(Uri.parse("https://example.com/cover.png"))
              .build()
          )
          .build()
      )
      playWhenReady = false
      repeatMode = Player.REPEAT_MODE_ONE
      prepare()
    }
  }
  DisposableEffect(exoPlayer) { onDispose { exoPlayer.release() } }
  val filterDrawerState = rememberDrawerState(DrawerValue.Closed)
  val pulseTransition = rememberInfiniteTransition(label = "pulse")
  val pulseRadius by
    pulseTransition.animateFloat(
      initialValue = 6f,
      targetValue = 14f,
      animationSpec =
        infiniteRepeatable(
          animation = tween(durationMillis = 600, easing = LinearEasing),
          repeatMode = RepeatMode.Reverse,
        ),
      label = "pulseRadius",
    )
  val textMeasurer = rememberTextMeasurer()

  rememberTool(
    name = "set_forecast_city",
    description = "Update the active forecast city and temperature units.",
    readOnly = false,
    consequential = true,
    scope = ToolScope.Foreground,
    available = city.isNotEmpty(),
    parameters =
      mapOf(
        "city" to
          ToolParam(
            type = "string",
            description = "Target city name",
            required = true,
            bind = "city",
          ),
        "units" to
          ToolParam(
            type = "string",
            description = "Temperature unit system",
            enumValues = listOf("metric", "imperial"),
            bind = "units",
          ),
      ),
  ) { args ->
    count += 1
    return@rememberTool mapOf("updatedCity" to args["city"], "calls" to count)
  }
  rememberTool(name = "submit_booking", description = "Submit the booking form.", form = "booking")

  Column(
    verticalArrangement = Arrangement.spacedBy(12.dp),
    modifier =
      Modifier.fillMaxSize()
        .verticalScroll(rememberScrollState())
        .padding(24.dp)
        .background(AetherTheme.colors.surface, RoundedCornerShape(AetherTheme.radius.lg))
        .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp))
        .borderBottom(1.dp, AetherTheme.colors.borderSubtle)
        .id("root")
        .className("hero")
        .lang(sys.locale)
        .minHeight("100vh")
        .onVisible(ratio = 0.5f, once = true) { haptic("impactLight") }
        .onSwipeLeft { ev -> if (ev.velocityX > 300.0) navigate("/next") }
        .tracking(id = "counter_root", type = "impression"),
  ) {
    Text(
      text = stringResource("counter.title", "count" to count),
      style = MaterialTheme.typography.headlineMedium,
      color = if (theme == "dark") Color.White else AetherTheme.colors.text,
      modifier = Modifier.a11yHeadingLevel(2),
    )
    Text(
      text = pluralStringResource("counter.items", rows.size, "n" to rows.size),
      color = AetherTheme.colors.textMuted,
      fontSize = 14.sp,
      fontWeight = FontWeight.Medium,
      modifier = Modifier.paragraph().whiteSpace("pre-line"),
    )
    Text(text = formatNumber(1234.5, "currency:USD") + " · " + formatDateTime(0L, "medium"))
    Text(text = product["title"] as String? ?: rows.firstOrNull()?.get("title") as String? ?: "")
    Text(
      text =
        formatNumber(
          parseNumber("$9.99", mapOf("style" to "currency", "currency" to "USD")) ?: 0.0,
          mapOf("style" to "currency", "currency" to "USD", "locale" to "en-US"),
        )
    )
    Text(text = formatList(favorites) + formatRelativeTime(-1, "day"))
    Button(
      onClick = {
        count += 1
        updateProduct(mapOf("views" to count), rollbackId = "views")
      },
      enabled = !feedMeta.loading && !setMeta.loading,
    ) {
      Text("Increment")
    }
    TextButton(onClick = { back() }) { Text("Back") }
    OutlinedButton(onClick = { navigate("/settings", prefetch = "eager", transition = "slide") }) {
      Text("Settings")
    }
    TextButton(onClick = { Aether.mcpApp.sendMessage("Picked $city") }) { Text("Tell the host") }
    TextButton(onClick = { auth.signIn(onError = { err -> Aether.dialog.alert(err.message) }) }) {
      Text("Sign in")
    }
    TextButton(
      onClick = {
        Aether.setLocale("ja")
        focus("search", selectAll = true)
        scrollIntoView("results")
        video.play()
        removeProduct(rollbackId = "undo")
        feedMeta.refetch()
        fetchResource("feed", force = true)
        serverAction(
          "/api/like",
          params = mapOf("id" to product["id"]),
          rollbackId = "like_op",
          onError = { favorites = emptyList() },
        )
        delayed(1500) { pendingSelection = null }
        Camera.scanQrCode(onSuccess = { code -> city = code })
        Clipboard.writeText(units)
        share(title = "Aether", url = "https://example.com")
      }
    ) {
      Text("Everything")
    }

    Form(id = "booking", onSubmit = { navigate("/booked") }) {
      OutlinedTextField(
        value = city,
        onValueChange = { city = it },
        label = { Text("Destination") },
        singleLine = true,
        modifier = Modifier.formField("city", required = true, minLength = 2),
      )
      Button(onClick = {}, modifier = Modifier.formSubmit()) { Text("Book") }
    }
    Checkbox(checked = count > 0, onCheckedChange = { if (it) count = 1 }, label = "Notify me")
    DatePicker(value = "2026-08-17", onValueChange = { city = it }, placeholder = "YYYY-MM-DD")
    Dialog(open = count < 0, ariaModal = true, onDismissRequest = { count = 0 }) { Text("Modal") }
    CameraView(facing = "back", onBarcodeScanned = { ev -> city = ev.data.orEmpty() }) {
      Box(modifier = Modifier.position("absolute").left(8.dp).right(8.dp).lineHeight("100%"))
    }
    Canvas(modifier = Modifier.size(120.dp, 60.dp), animate = true, targetFps = 60) {
      if (pointer.isDown) scratch[0] = pointer.x + frame.dt + t
      ctx.font = "12px sans-serif"
      ctx.fillText("x", scratch[0], 12f)
    }
    Canvas(modifier = Modifier.size(100.dp, 24.dp)) {
      drawCircle(
        color = AetherTheme.colors.primary,
        radius = pulseRadius,
        center = Offset(12f, 12f),
      )
      val linePath =
        Path().apply {
          moveTo(28f, 12f)
          lineTo(96f, 12f)
        }
      drawPath(path = linePath, color = Color.White, style = Stroke(width = 2f))
      drawText(textMeasurer = textMeasurer, text = "Mid", topLeft = Offset(40f, 4f))
    }
    Text(
      text =
        buildAnnotatedString {
          withLink(LinkAnnotation.Url("https://example.com/docs")) { append("Docs") }
        },
      color = AetherTheme.colors.primary,
    )
    Text(
      text =
        buildAnnotatedString {
          withLink(LinkAnnotation.Clickable("help") { count += 1 }) { append("Help") }
        }
    )
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Rtl) {
      ModalNavigationDrawer(
        drawerState = filterDrawerState,
        drawerContent = {
          CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
            ModalDrawerSheet { Text("Filters") }
          }
        },
      ) {
        CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) { Text("Body") }
      }
    }
    DestructiveButton(onClick = { removeProduct(rollbackId = "undo") }) { Text("Delete") }
    Button(
      onClick = { units = "metric" },
      colors =
        if (units == "metric") ButtonDefaults.buttonColors()
        else ButtonDefaults.outlinedButtonColors(),
      border = if (units == "metric") null else ButtonDefaults.outlinedButtonBorder(enabled = true),
      modifier = Modifier.semantics { contentDescription = "Metric units" }.a11yHint("Celsius"),
    ) {
      Text("Metric")
    }
    Badge(containerColor = MaterialTheme.colorScheme.secondaryContainer) { Text("Beta") }
    FilledTonalButton(
      onClick = { back() },
      modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
      contentPadding = ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
    ) {
      Text("Edit")
    }
    Box(modifier = Modifier.size(48.dp).zoomable().loading("lazy").gallery("feed"))

    Suspense(fallback = { CircularProgressIndicator() }) {
      Text(text = feed?.toString() ?: "", modifier = Modifier.skeleton(feedMeta.loading))
    }
    ErrorBoundary {
      Fallback { Text("Could not load the feed.") }
      Text(guest.input["topic"]?.toString() ?: "")
    }
    LazyView(src = "/lazy_feed_item") { Text("Loading...") }
    McpApp(
      uri = "ui://weather/forecast",
      server = "weather",
      format = McpAppFormat.Auto,
      displayMode = McpAppDisplayMode.Inline,
      input = mapOf("city" to city),
      onToolCall = { ev -> city = ev["city"]?.toString() ?: city },
    )
    Video(
      src = "https://example.com/intro.mp4",
      id = "intro_video",
      controls = true,
      mediaSession = MediaSession(title = "Intro", artist = "Aether"),
      pip = Pip.Auto,
      onEnded = { ev -> count = ev.duration.toInt() },
    )
    PlayerSurface(player = exoPlayer, modifier = Modifier.size(160.dp, 90.dp))
    AndroidView(
      factory = { ctx -> PlayerView(ctx).apply { player = exoPlayer } },
      modifier = Modifier.size(160.dp, 90.dp),
    )
    AndroidView(
      factory = { ctx ->
        WebView(ctx).apply {
          settings.javaScriptEnabled = true
          loadDataWithBaseURL(null, "<p>Inline</p>", "text/html", "UTF-8", null)
        }
      },
      modifier = Modifier.height(120.dp),
    )
    TextButton(onClick = { exoPlayer.seekTo(15_000L) }) { Text("Seek") }
    Lottie(src = "/anim/confetti.json", loop = true, modifier = Modifier.size(96.dp))
    NativeView(type = "CustomCard", props = mapOf("title" to "Custom"))
  }
}

// The system code scanner, as Google code scanner documents it.
@Composable
fun CodeScannerSample() {
  val context = LocalContext.current
  val scanner = remember {
    GmsBarcodeScanning.getClient(
      context,
      GmsBarcodeScannerOptions.Builder()
        .setBarcodeFormats(Barcode.FORMAT_QR_CODE, Barcode.FORMAT_AZTEC)
        .enableAutoZoom()
        .build(),
    )
  }
  var scanned by remember { mutableStateOf("") }
  var status by remember { mutableStateOf("") }
  Button(
    onClick = {
      scanner
        .startScan()
        .addOnSuccessListener { barcode -> scanned = barcode.rawValue ?: "" }
        .addOnCanceledListener { status = "Cancelled" }
        .addOnFailureListener { e -> status = e.message ?: "Scan failed" }
    }
  ) {
    Text(scanned.ifEmpty { status })
  }
}

---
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
name: aether_compose_migrate
description: Migrates existing standard Jetpack Compose (.kt) screens into Aether Kotlin Compose DSL (.kt) or directly into Aether's primary JSX (.tsx) authoring dialect.
---

# Aether Jetpack Compose / Kotlin Migration Skill (`aether_compose_migrate`)

Use this skill when migrating:

1.  **Standard Android Jetpack Compose (`androidx.compose.*`) -> Aether Kotlin
    Compose DSL (`.kt`)**
2.  **Standard Jetpack Compose or Aether Kotlin (`.kt`) -> Aether JSX (`.tsx`,
    recommended default dialect)**

## Path A: Standard Jetpack Compose -> Aether Kotlin (`.kt`)

1.  **Switch Imports & Add `@Screen`**:
    -   Keep standard `androidx.compose.*` imports (plus
        `android.webkit.WebView`, `androidx.compose.ui.viewinterop.AndroidView`,
        and `androidx.media3.*` when embedding `WebView` or Media3 `ExoPlayer` /
        `PlayerSurface` / `PlayerView`). Replace arbitrary `android.view.*` /
        `android.widget.*` imports (`AE2002`) with Compose equivalents, and add
        `import com.google.aetherux.*` only for Aether-only APIs such as
        `@Screen`, `Video` (when `poster` / `pip` / `background` /
        `remotePlayback` are needed), or `Audio`.
    -   Annotate the top-level `@Composable` entrypoint with
        `@Screen(title = "...")`.
2.  **Replace `ViewModel` / `Flow` / Coroutines with Declarative Hooks**:
    -   Replace `viewModel.uiState.collectAsState()` with
        `var x by remember { mutableStateOf(...) }`,
        `rememberSaveable("key", init)`, or
        `rememberPersistentState("key", init)`.
    -   Replace imperative `LaunchedEffect` / Retrofit calls with
        `rememberQuery(id, url)`, `rememberEntity(type, key)`, or
        `rememberEntitySet(id, url, entityType = "...")`.
    -   Remove `ComposeView`, unsupported `AndroidView` factories (anything
        other than `WebView` or Media3 `PlayerView`), and `runBlocking` /
        `Thread.sleep` (`AE2002`, `AE2003`).
3.  **Shared Styles**:
    -   Reference CSS class modifier extensions from `src/styles/global.css`
        (e.g. `Modifier.className("tutorial-card-surface")`).

## Path B: Jetpack Compose / Aether Kotlin (`.kt`) -> Aether JSX (`.tsx`)

### Composable-to-JSX Mapping Reference

Jetpack Compose / Aether Kotlin (`.kt`)                                               | Aether JSX (`.tsx`)
:------------------------------------------------------------------------------------ | :------------------
`@Screen(title = "Home") @Composable fun HomeScreen()`                                | `export const metadata = { title: 'Home' }; export default function HomeScreen()`
`var count by remember { mutableStateOf(0) }`                                         | `const [count, setCount] = useState(0);`
`var draft by rememberSaveable { mutableStateOf("") }`                                | `const [draft, setDraft] = useSession('');` (stored under `session.draft`)
`var saved by rememberPersistentState("saved", "")`                                   | `const [saved, setSaved] = useStorage('');` (stored under `storage.saved`)
`val q = rememberQuery("q", "/api")`                                                  | `const [q, { loading, error, refetch }] = useQuery('q', '/api');`
`name.ifEmpty { "Anonymous" }`                                                        | `name || 'Anonymous'` (Kotlin `?:` replaces only null)
`Column(verticalArrangement = Arrangement.spacedBy(12.dp)) { ... }`                   | `<VStack style={{gap: 12}}>...</VStack>`
`Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { ... }`                     | `<HStack style={{gap: 8}}>...</HStack>`
`Box(modifier = Modifier.padding(16.dp)) { ... }`                                     | `<div style={{padding: 16}}>...</div>`
`fun FeedScreen(newsFeed: List<Map<String, Any?>> = emptyList())`                     | `props.news_feed` (screen data arrives as the screen's parameters)
`LazyColumn { items(rows, key = { it["id"] as String }) { row -> ... } }`             | `{rows.map((row) => (<div key={row.id}>...</div>))}`
`row["title"] as String`, `row["done"] as Boolean`                                    | `row.title`, `row.done` (server data is a `Map<String, Any?>`)
`Button(onClick = { count += 1 }) { Text("Go") }`                                     | `<Button variant="primary" onClick={() => setCount(count + 1)}>Go</Button>`
`DestructiveButton(onClick = { remove() }) { Text("Delete") }`                         | `<Button variant="destructive" onClick={() => remove()}>Delete</Button>`
`OutlinedTextField(value = text, onValueChange = { text = it })`                      | `<Input value={text} onChange={(e) => setText(e.target.value)} />`
`navigate("/next")`                                                                   | `Aether.router.push('/next')` (or `const router = useRouter(); router.push('/next')`)
`Aether.host("fn_id", "k" to v)`                                                      | `Aether.host('fn_id', { k: v })`
`AetherTheme.colors.surface`                                                          | `'var(--color-surface)'`
`stringResource("i18n.key")`                                                          | `t('i18n.key')`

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
name: aether_kt_migrate
description: Migrates existing standard Jetpack Compose (.kt) screens into Aether Kotlin Compose DSL (.kt) or directly into Aether's primary JSX (.tsx) authoring dialect.
---

# Aether Jetpack Compose / Kotlin Migration Skill (`aether_kt_migrate`)

Use this skill when migrating:

1.  **Standard Android Jetpack Compose (`androidx.compose.*`) -> Aether Kotlin
    Compose DSL (`.kt`)**
2.  **Standard Jetpack Compose or Aether Kotlin (`.kt`) -> Aether JSX (`.tsx`,
    recommended default dialect)**

## Path A: Standard Jetpack Compose -> Aether Kotlin (`.kt`)

1.  **Switch Imports & Add `@Screen`**:
    -   Replace `android.*` and `androidx.compose.ui.viewinterop.*` imports
        (`AE2002`) with `androidx.compose.runtime.*` and
        `com.google.aetherux.dsl.*`.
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
    -   Remove `AndroidView`, `ComposeView`, and `runBlocking` / `Thread.sleep`
        (`AE2002`, `AE2003`).
3.  **Shared Styles**:
    -   Reference CSS class modifier extensions from `src/styles/global.css`
        (e.g. `Modifier.className("tutorial-card-surface")`).

## Path B: Jetpack Compose / Aether Kotlin (`.kt`) -> Aether JSX (`.tsx`)

### Composable-to-JSX Mapping Reference

Jetpack Compose / Aether Kotlin (`.kt`)                                               | Aether JSX (`.tsx`)
:------------------------------------------------------------------------------------ | :------------------
`@Screen(title = "Home") @Composable fun HomeScreen()`                                | `export const metadata = { title: 'Home' }; export default function HomeScreen()`
`var count by remember { mutableStateOf(0) }`                                         | `const [count, setCount] = useState(0);`
`var draft by rememberSaveable("draft", "")`                                          | `const [draft, setDraft] = useSession('');` (stored under `session.draft`)
`var saved by rememberPersistentState("saved", "")`                                   | `const [saved, setSaved] = useStorage('');` (stored under `storage.saved`)
`val q = rememberQuery("q", "/api")`                                                  | `const [q, { loading, error, refetch }] = useQuery('q', '/api');`
`Column(modifier = Modifier.gap(12.dp)) { ... }`                                      | `<VStack style={{gap: 12}}>...</VStack>`
`Row(modifier = Modifier.gap(8.dp)) { ... }`                                          | `<HStack style={{gap: 8}}>...</HStack>`
`Box(modifier = Modifier.padding(16.dp)) { ... }`                                     | `<div style={{padding: 16}}>...</div>`
`LazyColumn { items(list, key = { it.id }) { item -> ... } }`                         | `{list.map((item) => (<div key={item.id}>...</div>))}`
`Button(variant = ComponentVariant.Primary, onClick = { count += 1 }) { Text("Go") }` | `<Button variant="primary" onClick={() => setCount(count + 1)}>Go</Button>`
`Input(value = text, onValueChange = { text = it.toString() })`                       | `<Input value={text} onChange={(e) => setText(e.target.value)} />`
`navigate("/next")`                                                                   | `Aether.router.push('/next')` (or `const router = useRouter(); router.push('/next')`)
`Aether.host("fn_id", "k" to v)`                                                      | `Aether.host('fn_id', { k: v })`
`AetherTheme.colors.surface`                                                          | `'var(--color-surface)'`
`stringResource("i18n.key")`                                                          | `t('i18n.key')`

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
title: "State and data scopes"
sidebar_title: "State and data scopes"
description: "Five state scopes (props, state, session, storage, sys), cross-dialect state and entity hooks, optimistic rollback, and server state_delta patches."
layout: "default"
---

Aether evaluates reactive bindings locally in Rust using Common Expression
Language (CEL) ASTs and declarative state commands—no JavaScript VM is needed
for standard state, derived expressions, or optimistic entity updates.

## Five state scopes

| Scope | Lifetime and backing store | Access and trust rules |
| :--- | :--- | :--- |
| **`props`** | Read-only parent component props or request-time server data (`props.user`). | Available across the component tree. |
| **`state`** | Mutable screen-local state (`state.<key>`); resets when the route unmounts. | Untrusted routes are confined to `sandbox.*` keys. |
| **`session`** | In-memory process state (`session.<key>`, `sessionStorage` on web) preserved across route navigations. | Trusted routes only. |
| **`storage`** | Durable on-device storage (`storage.<key>`, SQLite on mobile, `localStorage` on web). | Trusted routes only. |
| **`sys`** | Read-only device and viewport signals (`sys.theme`, `sys.screenWidth`, `sys.locale`). | Readable on all routes. |

Seed offline or preview data by placing a `<route>.mock.json` sidecar next to
your route file, or import a static `.json` file (`import data from "./d.json"`
seeds `state.data` at compile time; missing or malformed JSON fails with
`AE1063`).

## Cross-dialect state and resource primitives

| Purpose | Compose (`.kt`) | SwiftUI (`.swift`) | JSX (`.tsx`) | Flutter (`.dart`) |
| :--- | :--- | :--- | :--- | :--- |
| **Screen state** | `remember { mutableStateOf(...) }` | `@State` | `useState(init)` | `State<T>` fields + `setState` |
| **Session state** | `rememberSessionState(key, init)` | `@SceneStorage(key)` | `useSession(init)` / `useSession(key, init)` | `@SessionState` |
| **Persistent storage** | `rememberStorageState(key, init)` | `@AppStorage(key)` | `useStorage(init)` / `useStorage(key, init)` | `@PersistentState` |
| **Cached HTTP query** | `rememberQuery(id, url)` | `@AetherQuery(id, url:)` | `useQuery(id, url, opts?)` | `@QueryResource` |
| **Normalized entity** | `rememberEntity(type, id)` | `@AetherEntity(type, id:)` | `useEntity(type, id)` | `@EntityResource` |
| **Entity collection** | `rememberEntitySet(id, opts)` | `@AetherEntitySet(id, ...)` | `useEntitySet(id, opts)` | `@EntitySetResource` |
| **Form and context** | `serverAction(...)`, lexical params | `Aether.dispatchAction(...)` | `useActionState`, `useOptimistic`, `useContext` | `http.post` + `setState` |

Compiler constraints on state declarations:

*   **Literal initializers (`AE1059`, `AE1069`)**: State initial values must be
    compile-time literals (`AE1059`). A string that looks like JSON, such as a
    code editor's `useState('{"kind": "plan2d"}')`, starts as a string on every
    client; pass an actual array or object literal (`useState([1, 2])`) when you
    mean a collection. `AE1069` rejects JSON text only where a client reads the
    value back from untyped text: `useStorage` seeds, experiment defaults, and
    state in a component rendered under a condition.
*   **No local state inside repeater rows (`AE1090`)**: Components rendered
    inside `.map(...)` or `renderItem` inline into one shared repeater template
    (`Each`). Declaring `useState` inside a repeated child component shares one
    state slot across every row (`AE1090`); store per-item state on the list
    record, in a map keyed by item ID, or via `useEntity`.
*   **Custom hook and component state scoping (`AE1111`, `AE1112`)**: Aether
    inlines custom hooks (`use*`) and child components statically at compile
    time. `useState` declared inside a custom hook or child component is scoped
    per call site (`<Name>_N__<var>`) so multiple instances stay independent;
    use the hook's returned state and setter bindings instead of literal
    `Aether.read("var")` / `Aether.write("var", ...)` calls (`AE1112`).
    `useStorage` and `useSession` always stay global (`storage.<key>`,
    `session.<key>`) with no instance prefix so persisted settings survive
    refactoring; pass an explicit flat identifier key
    (`useStorage("density", "cozy")`, `useSession("tab", "inbox")`, validated
    by `AE1111`) when sharing or parameterizing a storage hook. JavaScript-tier
    handlers inside custom hooks hoist once per hook instance into the route's
    script module rather than duplicating at every call site, while pure typed
    handlers stay zero-JS.
*   **Top-level statements (`AE1113`, `AE1114`)**: Statements at the top of the
    route or of a module it imports (`Object.assign(registry, {...})`,
    `init()`, a loop) run once when the screen's scripts load, in the order
    JavaScript evaluates modules. A statement that throws is reported to the
    console and the screen keeps working. One that needs something with no value
    at run time (JSX, a component, a package import, `import.meta`, a top-level
    `await`) is left out with `AE1113`. `AE1114` warns when a hook binding hides
    an import of the same name that nothing else uses, as in
    `import { setMode } from './api'` beside `const [mode, setMode] = useState()`.
*   **Typed bindings (`AE1042`–`AE1044`, `AE1058`)**: Multi-select choice lists
    must bind to array state rather than scalar strings (`AE1042`, `AE1043`).
    Unsupported binding expressions or list filters emit `AE1058` or `AE1044`.

## Normalized entities and optimistic rollback

`useQuery` and `useEntitySet` require an explicit `fetchUrl` (`AE1083`), and
`useEntitySet` requires an `entityType` string without `:` (`AE1082`). Because
every route shares one app-wide cache entry per resource `id`, two routes that
declare the same `id` with different cache or fetch options fail the build
(`AE1089`).

Pair `rollbackId` on `updateEntity` (or `removeEntity`) with
`rollbackOnError: true` on `Aether.serverAction` (`serverAction` in Compose,
`Aether.dispatchAction` in SwiftUI) to roll back failed mutations automatically:

```tsx
export default function PostCard({ postId }: { postId: string }) {
  const [post, updatePost] = useEntity("post", postId);

  const handleLike = () => {
    updatePost(
      (prev) => ({ likes: (prev?.likes || 0) + 1 }),
      { rollbackId: "rb_like" }
    );
    Aether.serverAction(
      "/api/posts/like",
      { id: postId },
      { rollbackOnError: true, rollbackId: "rb_like" }
    );
  };

  return <Button onClick={handleLike}>Likes: {post?.likes || 0}</Button>;
}
```

If a background refetch or server delta arrives while an optimistic edit is in
flight, Aether rebases the fresh server fields underneath the pending optimistic
values so a later rollback restores the newest server snapshot.

## Incremental `state_delta` responses

Action endpoints (`POST` JSON or gRPC `SubmitAction`) can patch state and
normalized entities in place without retransmitting the layout tree, preserving
scroll position, input focus, and active animations:

```json
{
  "state_delta": [
    { "op": "replace", "path": "/likes", "value": 43 },
    { "op": "add", "path": "/comments", "value": { "id": "c1", "text": "Nice!" } }
  ],
  "result": { "status": "ok" },
  "entities": {
    "comment:c1": { "id": "c1", "text": "Nice!" }
  }
}
```

| Patch `op` | Target | Client behavior |
| :--- | :--- | :--- |
| **`replace`** | Scalar, map, or list key | Updates the key and re-evaluates only dependent bindings. |
| **`add`** | List key | Appends items (creating the list if unset) and mounts only new repeater rows. |
| **`remove`** (with `value`) | List key | Removes items deep-equal to `value` while keeping remaining row instances. |
| **`remove`** (no `value`) | Any state key | Deletes the key from the state store. |

## Built-in `sys` environment keys

| Key | Type | Description |
| :--- | :--- | :--- |
| `sys.platform` | `"android" \| "ios" \| "web" \| "flutter"` | Host platform identifier. |
| `sys.screenWidth`, `sys.screenHeight` | `number` | Viewport dimensions in density-independent pixels (`dp` or CSS `px`). |
| `sys.theme` | `"light" \| "dark"` | Active system or app color scheme. |
| `sys.contrast` | `"normal" \| "more"` | Active high-contrast accessibility preference. |
| `sys.locale`, `sys.deviceLocale` | `string` | Negotiated app locale (messages) and device regional locale (number and date formatting). |
| `sys.dir` | `"ltr" \| "rtl"` | Active layout direction. |
| `sys.network` | `"wifi" \| "cellular" \| "offline"` | Device connectivity state (`sys.offline.pending` and `sys.offline.rejected` track queued offline edits). |
| `sys.experiments` | `Record<string, unknown>` | Active experiment flags and variant assignments. See [Run experiments](experimentation). |

## What's next

*   Configure route transitions, SWR caching, and offline queues in
    [Routes, cache, and prefetch](navigation).
*   Share state between a native host app and `AetherHost` in
    [Embed AI-generated UI](quickstart).
*   Handle server actions on the backend in [Configure the server](server).

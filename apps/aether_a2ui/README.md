<!--
Copyright 2026 Google LLC

Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

    http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.
-->

# A2UI on Aether: static and interactive surfaces

A2UI v1.0 surfaces rendered natively on Android, iOS and the web by an
unmodified Aether client. An `.a2ui.json` (one array of messages) or
`.a2ui.jsonl` (one message per line) file in `src/` is a route, like a `.tsx`,
`.kt` or `.md` file: the bundler precompiles it to `dist/<route>.pb`, and in
development the server compiles it on request. Both use `compilers/a2ui`; no
A2UI code runs on the client.

| Route                       | Source                                   | Shows               |
| --------------------------- | ---------------------------------------- | ------------------- |
| `/`                         | `src/index.tsx`                          | Landing page        |
| `/restaurants`              | `src/restaurants.a2ui.json` +            | Interactive         |
:                             : `server/main.rs`                         : Restaurant Finder   :
:                             :                                          : session             :
:                             :                                          : (`book_restaurant`  :
:                             :                                          : -> `submit_booking` :
:                             :                                          : -> `new_search`)    :
| `/restaurants/booking`      | `src/restaurants/booking.a2ui.json`      | Two-way bound       |
:                             :                                          : inputs and          :
:                             :                                          : client-side         :
:                             :                                          : `checks`            :
| `/restaurants/confirmation` | `src/restaurants/confirmation.a2ui.json` | `formatString`,     |
:                             :                                          : `pluralize`,        :
:                             :                                          : `formatDate`        :
| `/contact`                  | `src/contact.a2ui.jsonl` +               | Inputs, validation, |
:                             : `server/main.rs`                         : tabs, slider and    :
:                             :                                          : `submitContactForm` :
:                             :                                          : action              :

`/api/a2ui` is listed in `sandbox.allowed_rpc`, so `action.event`s on A2UI
surfaces compile to `SERVER_ACTION` requests posted to `/api/a2ui`. The app's
backend in `server/main.rs` embeds `aether_server_lib` with a `LayoutProvider`
backed by `aether_a2ui_compiler::session::Session`, decodes incoming actions
with `aether_a2ui_compiler::action_message`, runs the scripted Restaurant Finder
agent, and returns `ActionResponse` (`tree_patches` + `state_delta`) for native
clients or `{}` for web reload-on-action.

## Run it

Option A (embedded production/standalone server):

```sh
bazel run //apps/aether_a2ui/server:server
```

Option B (`aether dev` proxying `/api/*` to the backend via `server.backend`):

```sh
bin/aether dev --app apps/aether_a2ui
```

Open `/restaurants` on the web, or point the Android / iOS harness at the
server.

## Tests

```sh
bazel test //apps/aether_a2ui/...
```

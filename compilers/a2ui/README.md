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

# A2UI v1.0, v0.9 & Express compiler (`aether_a2ui_compiler`)

Compiles [A2UI](https://a2ui.org) **v1.0**, **v0.9** (`"v1.0"`, `"v0.9"`,
`"v0.9.1"`) JSON/JSONL agent-to-renderer messages and **A2UI Express v1.0**
(`.a2ui` / `<a2ui> ... </a2ui>`) DSL sources into an Aether `UIScreen`, so any
A2UI agent renders natively on Android (Compose), iOS (SwiftUI) and the web
(SSR + runtime) through Aether's existing clients, with no A2UI SDK on the
client. Other protocol versions are rejected with `A2UI1003`.

## Pipeline: single pass, zero copy, one arena

| Stage      | File               | What it does                      | Allocation   |
| ---------- | ------------------ | --------------------------------- | ------------ |
| Express    | `src/express.rs`   | Compiles compact `.a2ui` (`<a2ui> | Only invoked |
: (optional) :                    : ... </a2ui>`) DSL into A2UI v1.0  : for `.a2ui`  :
:            :                    : JSON/JSONL messages, and          : / Express    :
:            :                    : decompiles A2UI v1.0 JSON/JSONL   : sources;     :
:            :                    : surfaces back to canonical        : bypassed for :
:            :                    : `.a2ui` DSL.                      : JSON/JSONL.  :
| Scan       | `src/json.rs`      | One pass over the input into a    | One          |
:            :                    : flat tape of 16-byte nodes.       : preallocated :
:            :                    : Containers record their subtree   : `Vec<Node>`; :
:            :                    : end, so skipping a value is O(1). : strings      :
:            :                    : Accepts JSONL, arrays,            : borrowed     :
:            :                    : `{"messages"\: [...]}` and single : from the     :
:            :                    : messages. Depth and size bounded. : source,      :
:            :                    :                                   : escaped      :
:            :                    :                                   : strings      :
:            :                    :                                   : decoded once :
:            :                    :                                   : into one     :
:            :                    :                                   : side buffer. :
| Fold       | `src/model.rs`,    | Applies `createSurface` /         | Handles into |
:            : `src/data.rs`      : `updateComponents` /              : the tape     :
:            :                    : `updateDataModel` /               : only.        :
:            :                    : `deleteSurface` in order\: a      :              :
:            :                    : borrowed adjacency list per       :              :
:            :                    : surface (last definition wins)    :              :
:            :                    : and a flattened data model.       :              :
| Lower      | `src/lower.rs`,    | Walks each surface from `root`,   | The screen   |
:            : `src/controls.rs`, : writing every `UINode`,           : arena. No    :
:            : `src/expr.rs`      : `StateBinding`, CEL `Expr`,       : intermediate :
:            :                    : `ValidationRule` and `Command`    : tree; no     :
:            :                    : **in place** in the `UIScreen`'s  : message      :
:            :                    : upb arena                         : built        :
:            :                    : (`children_mut().push_default()`, : standalone   :
:            :                    : `*_mut()`).                       : and copied   :
:            :                    :                                   : in.          :

`src/session.rs` adds streaming: a `Session` appends message chunks, re-runs the
pass and diffs the result (`src/diff.rs`, at the wire level, without
materializing either tree) into `TreePatches` + a `StateDelta`. `src/action.rs`
rebuilds the A2UI v1.0 client-to-server `action` envelope from `SERVER_ACTION`
parameters (`action_message`). `src/ffi.rs` exposes the C ABI
(`aether_a2ui_compile`, `aether_a2ui_session_*`, `aether_a2ui_action_message`,
`aether_a2ui_last_report`).

## Mapping

### Messages

| A2UI v1.0 / v0.9                    | Aether                                 |
| ----------------------------------- | -------------------------------------- |
| `createSurface` (+ inline           | A surface in the screen; `catalogId`   |
: `components`, `dataModel`, `theme`) : resolves against basic, minimal,       :
:                                     : `/dist/a2ui/catalog.json`, or          :
:                                     : `CompileOptions\:\:catalogs` (else     :
:                                     : `A2UI1009`). `theme` seeds             :
:                                     : `<prefix>.__theme.*`, sets             :
:                                     : `UIScreen.title` from                  :
:                                     : `agentDisplayName`, and tints primary  :
:                                     : buttons with `primaryColor`.           :
| `updateComponents`                  | Upserts into the surface's adjacency   |
:                                     : list (`Surface` is reserved and        :
:                                     : rejected with `A2UI1007`).             :
| `updateDataModel`                   | Flattened leaves ->                    |
:                                     : `UIScreen.initial_state` (and          :
:                                     : `StateDelta` in a session). `value\:   :
:                                     : null` (or omitted `value` in v0.9)     :
:                                     : deletes. Element updates inside a list :
:                                     : (`/items/3`) are applied to the list   :
:                                     : literal.                               :
| `deleteSurface`                     | Removes the surface.                   |
| `callRendererFunction`              | Evaluated in `Session::push` against   |
: (`callFunction` in v0.9)            : the active catalog's `functions`       :
:                                     : (enforcing `allowedCallers` and        :
:                                     : `requiresUserActivation`), returning   :
:                                     : `rendererFunctionResponse` /           :
:                                     : `functionResponse` envelopes in        :
:                                     : `Update\:\:function_responses`.        :
| `agentFunctionResponse`             | Stores `value` under                   |
: (`functionResponse` in v0.9)        : `<prefix>.__fn_results.<callId>` or    :
:                                     : `error` under                          :
:                                     : `<prefix>.__fn_errors.<callId>`.       :

### Data model and bindings

* A surface's data lives under `sandbox.a2ui.<surfaceId>` (override with
  `CompileOptions::state_prefix`). `sandbox.` is the namespace an untrusted
  route may write and a server response may patch, and it is purged on
  navigation.
* Objects are flattened to dotted leaf keys (`/contact/email` ->
  `sandbox.a2ui.s.contact.email`) so an input that writes a key and a `Text`
  that reads it agree. Lists stay whole (a repeater iterates one key).
* `{"@path": "/a/b"}` -> CEL ident `prefix.a.b`; list indexes -> `_[_]`; an
  object path -> a struct literal over its leaves. Inside a `ChildList`
  template, relative paths read the row: `{"@path": "name"}` -> `item.name`
  (`item_1` / `index_1` for nested templates).
* Literal objects unescape `@@key` to `@key`.

### Components (v1.0 basic catalog)

| Component | Aether |
| --- | --- |
| `Text` | `NODE_TYPE_TEXT`. Static text is Markdown: `#`..`######` set the heading tag and size; `**`, `*`, `` ` ``, `[label](url)` become `StyledRun`s. A `formatString` template's heading marker still sets the heading. `caption` -> small muted text. |
| `Image` | `NODE_TYPE_IMAGE`; `fit` -> `image_aspect_scale`; `variant` -> size (`icon` 24, `avatar` 40 round, features, `header` full width); no `description` -> decorative. |
| `Icon` | `NODE_TYPE_ICON` with the shared icon table key (`calendarToday` -> `calendar_today`, else `material:`); `{svgPath}` -> `NODE_TYPE_SVG`. |
| `Video`, `AudioPlayer` | `NODE_TYPE_VIDEO` / `NODE_TYPE_AUDIO` with native controls; `posterUrl` -> `media_poster`. |
| `Row`, `Column` | `NODE_TYPE_STACK` with `justify` / `align`; `weight` -> `flex_grow` with a zero basis. |
| `List` | Vertical: a column (the screen already scrolls). Horizontal: `NODE_TYPE_SCROLL_VIEW`. |
| `ChildList` template | `NODE_TYPE_EACH` with `RepeaterInfo { items_state_key, item_variable_name, index_variable_name }`; the template is lowered once. |
| `Card` | Vertical stack with card chrome. |
| `Divider` | 1dp box (`SEMANTIC_TAG_HR` when horizontal). |
| `Tabs` | Tab button row writing a local index key; panels gated by `BINDING_FIELD_CONDITIONAL_RENDER`. |
| `Modal` | Trigger wrapped in a tap target setting a local key; content in `NODE_TYPE_DIALOG` (`dialog_visible_key`). |
| `Button` | `NODE_TYPE_BUTTON` (`primary` / `borderless` -> `ghost` / default -> `secondary`); `checks` -> `BINDING_FIELD_DISABLED = !(all checks)`. |
| `TextField` | `NODE_TYPE_INPUT` (`number`, `obscured` -> password, `longText` -> multiline) under a visible label; two-way via `input_state_key`. |
| `CheckBox` | `NODE_TYPE_CHECKBOX` with `label`; `input_state_key` + `onChange` write of `$event.checked`. |
| `ChoicePicker` | `NODE_TYPE_PICKER` with `select_options`; single choice reads the first element of a seeded list. |
| `Slider` | `NODE_TYPE_SLIDER`; `steps` -> `value_step = (max - min) / steps`. |
| `DateTimeInput` | `NODE_TYPE_DATE_PICKER` with `INPUT_TYPE_DATE` / `TIME` / `DATE_TIME`, ISO `min` / `max`. |

`accessibility.label` / `description` / `live` / `hidden` map to `a11y_label`,
`a11y_hint`, `a11y_live`, `a11y_hidden` (bound when dynamic). A component
referenced twice (a template shared by two lists, a Modal trigger also placed in
a column) is lowered again with a `~n` id suffix so ids stay unique.

### Functions

All v1.0 basic catalog functions lower to CEL the Aether evaluator (and the web
transcoder) already implement: `required`, `regex` (`matches`), `email`,
`length` (`size`), `numeric` (`Number`), `and` / `or` / `not`, `formatString`
(`${path}`, `${fn(arg:value)}`, `\${` escapes) -> `_+_` / `String`,
`formatNumber` / `formatCurrency` -> `formatNumber` with Intl options,
`formatDate` -> `formatDateTime` (TR35 pattern -> Intl components; the locale
decides order), `pluralize` (exact `zero` / `one` / `two`, else `other`),
`@index` (+ `offset`). `checks` become `ValidationRule`s.

### Actions

* `action.event` -> `COMMAND_TYPE_SERVER_ACTION` to the app-owned action
  endpoint (`CompileOptions::action_url`). Aether apps post to `/api/a2ui`
  (`ACTION_URL`), wired only when `sandbox.allowed_rpc` admits it
  (`action_url_for`); listing it is the opt-in. With no URL the event is left
  unwired and `A2UI1021` is reported. The action's `params_expr` carries `__a2ui_route`,
  `__a2ui_surface`, `__a2ui_event`, `__a2ui_source`, the resolved
  `userMessage`, the data model when `sendDataModel` is set, and every
  `context` entry (evaluated per row inside a repeater). On success the client
  replace-navigates to the route, fetching the surface the agent answered with.
* `action.functionCall` `openUrl` -> `COMMAND_TYPE_NAVIGATE`.

## Tools and tests

```sh
bazel test //compilers/a2ui:aether_a2ui_compiler_test
bazel run //compilers/a2ui:a2uic -- in.a2ui.json --out in.pb
```

`testdata/` holds the Restaurant Finder flow (list, booking, confirmation) and a
contact form that covers the rest of the catalog; the tests also transcode each
screen through the web SSR. All 43 examples of the upstream v1.0 basic catalog
compile without errors or warnings.

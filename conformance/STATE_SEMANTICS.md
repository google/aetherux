# Aether state semantics

The rules every Aether client (Android, iOS, web) and every producer (the
compilers, the dev server, `host_resolver`) implement for structured state,
state deltas, and resources. Two wire formats carry one set of semantics:

| Path                                 | Wire format                           |
| ------------------------------------ | ------------------------------------- |
| Compiler output                      | protobuf                              |
: (`LayoutResponse.screen`)            :                                       :
| Resource → Android / iOS (`Accept:   | protobuf `LayoutResponse`             |
: application/x-protobuf,              : (`state_delta`) or JSON               :
: application/json;q=0.9`)             :                                       :
| Resource → web (no protobuf          | JSON                                  |
: `Accept`)                            :                                       :
| HTTP server action → every client    | JSON                                  |
: (`Accept\: application/json` on      :                                       :
: mobile)                              :                                       :
| gRPC server action                   | protobuf `ActionResponse`             |
: (`ActionTransport.GRPC`) → Android / : (`state_delta`, `entities`, `result`) :
: iOS                                  :                                       :

The shared corpus (`conformance/testdata/state_semantics_corpus.json`) is the
arbiter: every case runs on the core (JSON and protobuf encodings), Android,
iOS, Flutter, and web. Visual and layout parity corpora
(`visual_style_zoo_corpus.json`, `visual_style_zoo_rgba.json`,
`mobile_layout_bounds_golden.json`, `rtl_layout_parity.pb`, and
`style_effects_parity.pb`, enforced by `conformance/corpus_invariants_test.rs`)
run across Android (`RenderParityTest.kt`, `FlexLayoutBoundsTest.kt`), iOS
(`RenderParityTest.swift`, `FlexLayoutBoundsTest.swift`), and Flutter
(`client/flutter/sdk/test/render_parity_test.dart`). Its `delta` steps are
client-side writes and pass the layout-command gate (§5); its `resource` steps
go through the resource path (§3).

## 1. Value model

`null`, bool, int64, double, string, list, object. Ints and doubles are
distinct. On the protobuf wire lists and objects are **always**
`LiteralValue.list_value` / `struct_value`; a `string_value` is always a string,
even when its text looks like JSON (`"[1]"`, `"007"`). The single encoder is
`//protocol:aether_literal_json`. Compiled `UIScreen.initial_state` is ingested
typed on every client, so a string seed that looks like JSON
(`useState('{"kind": "plan2d"}')`) is a string at first paint, after hydration,
and for every binding and script that reads it until it is written again. (On
Android, iOS and Flutter, writes through the untyped string API -- a native
text field's edits, a `SET_STATE` string literal -- are still read by their
spelling.)

## 2. Patch operations (`StatePatchOperation`, JSON `operations[]`)

| Op | Target | Result |
|---|---|---|
| `replace` | `state_path` | Sets the value. |
| `add` | `state_path` | A missing or non-list target is treated as `[]`. A **list** value is concatenated (spread); any other value is pushed as one item. `entity_ids` are appended to the set. |
| `remove` | `state_path` | When the target is a list and a value is given, every element **deep-equal** to the value is removed. Otherwise the key is deleted. |
| `replace` / `add` | `command_key` | Stores `commands` under the key in the screen's command table (§8). Dropped from an untrusted server response. A command that carries an expression is dropped (§8, "Server-sent commands take fixed values only"). |
| `remove` | `command_key` | Deletes the command-table entry. |

## 3. Resources (`ResourceSpec {id, append_key, cursor_key}`)

**Protobuf body** (a `LayoutResponse` whose `state_delta` is addressed by key):
an op on `append_key` appends (rule 2 `add`), an op on `cursor_key` sets the
cursor, an op on `id` replaces. These three keys are layout-authored and pass
the layout gate; any other key is gated as a server response.

**JSON body:**

1. If `append_key` is set: append `body` when it is an array, else the first
   truthy of `body[append_key]`, `body.items`, `body.data`, `body.results`
   (else nothing).
2. Else, the body (object or array) is written under `id`. This is the key the
   compilers bind a resource's data to (`const {data} = useQuery("id", ...)`
   reads state `id`).
3. If `cursor_key` is set and the body is an object, the cursor is the first
   truthy of `body.nextCursor`, `body.cursor`, else `body[cursor_key]`; it is
   written only when present.

**Dynamic URLs (`fetch_url_expr`).** A resource's endpoint is either a static
string (`fetch_url`) or a CEL expression evaluated against live state
(`fetch_url_expr`). Compilers never synthesize a default `/api/<id>` URL when
none is passed. When `fetch_url_expr` is set, the client evaluates it on mount
and whenever any state key it reads changes; if the evaluated URL is empty
(`""` or `null`), the resource is treated as disabled (no fetch, no loading or
error flip). When the evaluated URL changes to a non-empty URL, the client
fetches the new URL (or replays its fresh cache entry when within
`stale_time_ms`). Untrusted-route allowlist checks (`isRpcAllowed`) run against
the evaluated URL before each request.

**Caching:** append responses are never cached (replaying a page would append
it twice). Other responses are cached keyed by **(id, URL)** (the evaluated
request URL); `If-None-Match` is sent and a `304` replays the cached response
only when the URL matches. Mobile clients cache the raw `(content type, bytes)`
and replay a hit through the same core decoder
(`StateStore.apply_resource_response`, which reports whether a response is
cacheable), so a protobuf response is never re-encoded as JSON.

The dev server encodes one JSON page for protobuf clients with
`aether_literal_json::resource_state_delta`, which is the exact inverse of the
JSON rules above, so both encodings produce identical state. The core
conformance runner (`upb_parser.rs`, `state_semantics_conformance`) runs every
corpus case through both encodings.

## 4. Entities

**Typed identity.** Every entity is addressed by an explicit type and a bare
id, and its record key is `type:id` (`product:item_1`). No runtime infers a
type:

- An entity op carries `entity_type` and the bare `entity_id`. An op missing
  either, or whose type or id is empty or contains `:`, is rejected (logged and
  not applied).
- A set op's `entity_ids` are canonical `type:id` keys. A set op listing a key
  without `:` is rejected.
- A server `entities` map (`{"product:item_1": {...}}`) is keyed by record key;
  a key that is not `type:id` is rejected.

An entity update republishes every `EntitySet` that contains the entity.
Entity and set operations from an untrusted server response are dropped.

**Entity-set resources.** A resource with `entity_type` (declared by
`useEntitySet` / `rememberEntitySet`, which require a literal `entityType`)
normalizes each row of a JSON **array** body (no `append_key`) into the entity
store as `entity_type:<row id>`, and the set `id` lists those keys. A resource
without `entity_type` (`useQuery`) is never normalized.

**Wire-backed values (`entity_proto` + `ProtoSchemaTable`).** A host or server
may send a domain message as raw bytes (`StatePatchOperation.entity_proto`)
instead of flattening it into `LiteralValue`s, when the message's type is
registered by a `ProtoSchemaTable` (`UIScreen.proto_schemas`, registered
globally by full message name as the screen is parsed). The type is the op's
`entity_proto_type`, or for an entity op its `entity_type`'s entry in
`ProtoSchemaTable.entity_type_messages`. With a registered type:

- An **entity op** makes the record *wire-backed*: its fields are read from the
  bytes by proto name (or JSON name). `replace` replaces the message and drops
  the record's field overlay; `add` merges the bytes into the message
  (protobuf merge: scalars overwrite, messages merge, repeated fields append)
  and drops the overlay fields the bytes carry. Fields written afterwards
  (patches, `entity_properties`) overlay the message; removing a field clears
  it in the message. With a pending optimistic edit, edited fields keep their
  value and the message is written into the rollback snapshots too. Bytes that
  do not parse are rejected and the record is left as it was.
- A **`state_path` op** with no `value` writes the bytes decoded as an object.
- Values read as a generated getter returns them: an absent singular scalar
  without presence reads as its default; an absent message or field with
  presence is unset (null); absent repeated fields and maps read as `[]` and
  `{}`; integers are numbers (exact to 2^53), enums their number, `bytes`
  base64. Unknown fields are ignored on read and kept on write.
- An unregistered type leaves the op as before: an entity record keeps the
  bytes opaquely, a state op reads `value`.

Only the native core reads `entity_proto`; a server sends a web client the
decoded fields instead.

**Entity projection (`EntityBinding`).** Each `EntityBinding {state_key,
entity_type, entity_id_expr}` on a screen projects the normalized record
`entity_type:<eval(entity_id_expr)>` into `state_key` (e.g. `entities.product`)
with a synthetic `version` field holding the record's monotonic version, or
`null` when the evaluated id is empty or the record is absent. The projection
re-evaluates whenever any state dependency of `entity_id_expr` changes or the
bound entity record is mutated or deleted. `useEntity` / `rememberEntity` never
issue network fetches.

**Client entity patches (`COMMAND_TYPE_PATCH_ENTITIES`).** `PatchEntitiesParams`
carries an ordered list of `EntityPatch` entries (`KIND_MERGE` or
`KIND_DELETE`):

- **Snapshot, then apply.** Every patch's `entity_id_expr` and every field's
  `value_expr` are evaluated against the pre-command state snapshot before any
  mutation is applied. If any evaluation fails, or if an evaluated `entity_id`
  is empty or contains `:`, the entire command aborts with no state change.
- **Merge & delete.** `KIND_MERGE` writes `fields` into the record's field
  overlay and tombstones `remove_fields` without materializing lazy protobuf
  records, bumping `version` and notifying subscribers only when at least one
  field value changes. `KIND_DELETE` removes the record. All patches in one
  command commit in a single arena transaction and republish affected sets and
  `EntityBinding` projections once.
- **Trust gate.** Gated as a layout command: on an untrusted route the runtime
  drops `COMMAND_TYPE_PATCH_ENTITIES` and logs a diagnostic, and the compilers
  refuse entity updaters and removers at compile time.

**Rollback linkage (`rollback_id`).** A patch with a non-empty `rollback_id`
records the pre-mutation snapshot of each touched entity in a `RollbackStack`
frame keyed by `rollback_id` (multiple patches with the same `rollback_id` merge
into the same frame, keeping the earliest pre-mutation state of each entity,
capped at `MAX_ENTITY_ROLLBACK_FRAMES = 16`). When a `SERVER_ACTION` with
`rollback_on_error: true` and the same `rollback_id` fails, the runtime pops and
restores that frame **before** running `on_error` (so `on_error` sees the
restored entity state and projections); when the action succeeds (2xx), the
runtime commits and discards the frame.

## 5. Trust

Untrusted `storage.*` / `session.*` writes are redirected to `sandbox.*`. A
server response to an untrusted route (a `state_delta`, a merged body) may
write only `sandbox.*` keys; its other keys are dropped. The action's own
`target_state_key` / `target_binding` pass the layout gate instead. Renderer
bookkeeping (`sys.*`, `_aether*`) is never written from an untrusted route.
Forbidden keys (`__proto__`, `constructor`, `prototype`) are never written.

## 6. Action errors

When a `SERVER_ACTION` fails, every client writes `error_state_key` (`<key>`)
and `<key>_status` in the same batch as the rollback, before `on_error` runs.
`FETCH_RESOURCE` writes the same message to `resource.<id>.error`. The text is
byte-identical on every client (`common/src/http_errors.rs`; the web copy is
`client/web/runtime/src/http_errors.ts`, checked against it by the SSR tests):

| Failure                    | `<key>`                        | `<key>_status` |
| -------------------------- | ------------------------------ | -------------- |
| Non-2xx response           | `HTTP <status> <phrase>`, e.g. | the status     |
:                            : `HTTP 404 Not Found`; `HTTP    :                :
:                            : <status>` for a code with no   :                :
:                            : IANA phrase                    :                :
| No response                | `Network error: offline \|     | `0`            |
:                            : timeout | dns | tls | aborted  :                :
:                            : | unknown`                     :                :
| Unresolvable URL           | `Invalid URL`                  | `0`            |
| 2xx body the client cannot | `Undecodable response body`    | `0`            |
: apply                      :                                :                :
| gRPC status                | the `grpc-message` (or `gRPC   | `0`            |
:                            : error <code>`), with           :                :
:                            : `<key>_code` = the code        :                :

The phrase comes from the built-in IANA table, never from the wire (HTTP/2 has
no reason phrase; iOS localizes its own). The message never contains the URL,
query string or body, which authors may render; the URL and the raw platform
error go to the developer log. Browsers report DNS, TLS and refused connections
alike, so the web client reads them as `offline` when `navigator.onLine` is
false and `unknown` otherwise.

The JSX compiler lowers `fetch(url).then(res => { if (!res.ok) throw new
Error(msg) }).catch(err => ... err.message ...)` by prepending `SetState(<key>,
<key>_status != 0 ? msg : <key>)` to `on_error`: the thrown text on an HTTP
error, the runtime's message on a network error (which never reached the
ok-check in JavaScript either). `msg` is a string literal or a template whose
only response read is `res.status` (`<key>_status`).

**Dynamic server actions and general `fetch(url, init)` (`ServerActionParams`).**
`ServerActionParams` evaluates `url_expr` (taking precedence over `url`), merges
`params_expr` (a CEL map AST) over static `params`, evaluates `headers_expr` (a
CEL map AST, dropping forbidden headers, compared case-insensitively: `cookie`,
`authorization`, `host`, `origin`, `referer`, `set-cookie`, `content-length`,
`connection`, `transfer-encoding`, `x-aether-rollback-id`, and any `sec-*` or
`proxy-*`), and evaluates `body_expr` as the raw request body when set. On an
untrusted route the evaluated URL must pass the RPC allowlist before anything
is written or sent, and the request carries no credentials. A JSX `fetch` that
names a forbidden header stays a script, and is never sent over gRPC. `method` selects `GET`, `POST`, `PUT`, `PATCH`,
`DELETE`, or `HEAD` (defaulting to `POST` for `ACTION_RESPONSE_MODE_STATE_DELTA`
and `GET` for `ACTION_RESPONSE_MODE_RAW`). In `ACTION_RESPONSE_MODE_RAW`, a 2xx
response writes the raw body directly to `target_state_key` / `target_binding`
without parsing a state-delta envelope: as the value the body's JSON encodes
(the text itself when it is not JSON), or, with `response_as_text` (JS
`await res.text()`), as the exact text, never re-read from its spelling. A
`GET` or `HEAD` sends no body: `params` / `params_expr` are appended to the URL
as an `application/x-www-form-urlencoded` query string (non-string values as
their JSON text). A string `body_expr` is sent as `text/plain` unless a header
says otherwise; a JSX `fetch` whose body is `JSON.stringify(objectLiteral)`
sends the object as `params` with `application/json`, and
`JSON.stringify(anythingElse)` sends the text the `jsonStringify` binding
operation makes. When `response_binding` (`<r>`) is set, `<r>` is one
`{ok, status}` object: `ok` is `true` for 2xx and `false` otherwise, `status`
is the HTTP status, or `0` when no response arrived. It is written before
`on_success` or `on_error` runs, on every outcome; when
`http_errors_succeed` is `true`, non-2xx HTTP responses still run `on_success`
so handlers can branch on `<r>.ok` and `<r>.status`.

**Async continuations on `FETCH_RESOURCE`, `CLIPBOARD`, and `PARALLEL`.**
`FetchResourceParams`, `ClipboardParams`, and `ParallelCommandParams` carry
`on_success`, `on_error`, and `error_state_key` (plus `target_binding` on
`FetchResourceParams`) with the same batch and depth semantics as
`ServerActionParams`. A `CLIPBOARD` the route policy refuses (an untrusted
read, an untrusted write without a user gesture, or an untrusted write longer
than `SECURITY_MAX_CLIPBOARD_CHARS_UNTRUSTED`, 10 000 UTF-16 code units as
JavaScript's `string.length` counts them) is the promise's
rejection: it writes `error_state_key` and runs `on_error` when the command
has either, and otherwise it is skipped. An over-long write is refused whole,
never truncated, with the message `clipboard.writeText on an untrusted route is
limited to 10000 characters` (the gesture check comes first); trusted routes
have no cap. A refused command is skipped: `on_success` never runs, and the
commands after it in the same list still do, at every depth (an action's own
commands, a `BATCH`, a `CONDITIONAL` branch). Any other command the route's
policy refuses (an untrusted `SHARE` without a gesture, `CAMERA`, `AUTH`) is
skipped the same way. For `PARALLEL`, all inner commands are awaited; if all
succeed `on_success` runs once, after every inner command (so it reads their
writes), and if any fails `error_state_key` is written and `on_error` runs
once. Android and iOS do not yet join asynchronous
branches, so the compilers attach continuations to a `PARALLEL` only when
every branch is synchronous; `await Promise.all([...])` over requests stays a
script until they do.

## 6a. Offline action queue

An app lists server-action paths in `offline.queue` (`aether_app_config.json`;
`"/api/todos"` exactly, or `"/api/todos/*"` for every path under it). A client
queues an HTTP action to a path on that list on the app's own origin when its
request fails before any response arrives (on the web, also when
`navigator.onLine` is false, without trying). Instead of the §6 failure:

* The action's optimistic edits stay applied and nothing is written to
  `error_state_key`; `on_error` / `on_success` do not run.
* The request is stored exactly as it would have been sent (method, URL,
  headers, body), with the dispatching route's trust, so a replay never
  carries credentials the action did not have (§22). An entity edit made
  under the action's `rollback_id` is stored with it and re-applied after a
  reload, over whatever the server sent since.
* `sys.offline.pending` holds the number of queued actions.

When the device is online (the `online` event, the page becoming visible, or
the next page load), the queue is sent oldest first, one tab at a time, each
request with an `Idempotency-Key` header that stays the same across attempts:

| Reply | Outcome |
| ----- | ------- |
| 2xx | The entity edit is committed; the reply's `initial_entities` apply, and its state envelope too while the dispatching route is shown. |
| No response, 401, 408, 425, 429, 5xx | Kept; sending stops so later actions never overtake it. After five replies asking to retry, it is rejected. |
| Any other status | Rejected: the entity edit is rolled back, `sys.offline.rejected` = `{url, status}` (the path only) and an `aether:offline_action_rejected` event fires on `window`. |

An action not on the list, a GET or HEAD, a gRPC action, one in a foreign
origin's session (§22), a cancelled request, or one that would exceed 200
queued actions fails as in §6 (`Network error: offline`). An account change
(§22), `clearOfflineData()` (web) or `OfflineQueue.clear()` (Android,
iOS) discards the queue and rolls back its edits. Only list actions that are
idempotent or whose server honors `Idempotency-Key`: a request whose reply was
lost is sent again.

Android, iOS, and Flutter (`AetherOfflineActionQueue`) read the list from the
bundle the app ships (`AppPolicy.offline`, never from a server) and follow the
same rules, with these platform forms:

* The queue is a file in the app's no-backup storage (Android
  `noBackupFilesDir`, iOS Application Support excluded from backups); each
  entry is the request as built, before credentials, which a replay attaches
  afresh under the stored trust.
* It is sent when the host configures the queue at launch, when a network
  becomes available (`ConnectivityManager` / `NWPathMonitor`), and when the app
  returns to the foreground (iOS on its own; on Android the host calls
  `flushAsync()` from `onResume`).
* Each entry records the account signed in when it was queued; a resolved auth
  snapshot for any other account (or a sign-out) discards it and rolls back its
  edit. An `unknown` snapshot changes nothing, so a relaunch keeps the queue.
* The queued action's rollback frame is renamed to one unique to the entry
  (`StateStore::rename_entity_mutation`) and is never evicted by the 16-frame
  bound until the reply settles it. Frames live in memory: after a relaunch the
  optimistic entity edit is no longer shown, and the replayed reply brings the
  server's state.
* A rejection sets `sys.offline.rejected` and calls the host's
  `OfflineQueue.onRejected` instead of a DOM event.

## 7. Dialogs

An ALERT or CONFIRM `DIALOG` carries its button labels (`confirm_label`,
`cancel_label`; empty is the platform's "OK" / "Cancel") and a command list per
button (`on_confirm`, `on_cancel`). The lists are deferred: they run after the
dialog is answered, one level deeper than the dialog, and count toward the
batch and depth caps like any nested list.

| Case                         | Behavior                                    |
| ---------------------------- | ------------------------------------------- |
| CONFIRM, confirm pressed     | Write `true` to `target_state_key` /        |
:                              : `target_binding`, **then** run `on_confirm`  :
| CONFIRM, cancel pressed or   | Write `false`, then run `on_cancel`         |
: dismissed (back, Escape, the :                                             :
: scrim)                       :                                             :
| ALERT                        | Writes nothing. OK runs `on_confirm`;       |
:                              : dismissal runs `on_cancel` (Android makes   :
:                              : an alert dismissable only when it has an    :
:                              : `on_cancel`)                                :
| CUSTOM (`target_node_id`)    | Lists and labels are malformed: the         |
:                              : compilers refuse them and the web SSR has   :
:                              : no lowering for them                        :
| Untrusted route              | The in-viewport notice only: no write, and  |
:                              : neither list runs                           :

A dialog is answered once: a second answer (a late click, a dismissal after a
button) is ignored. On the web the dialog is the runtime's in-page modal
(`Aether.dialog.present`), which resolves `true`, `false`, or `null` for the
untrusted notice.

## 8. Data-bound commands and host functions

**Command table.** `UIScreen.command_table` maps a key to a `CommandList`.
A server that binds data carrying commands translates them, interns each list
under a content key, and puts the key (a string) in state. A delta can add,
replace or remove entries (`command_key`, §2).

**`Action.commands_ref`.** A CEL expression evaluated when the action is
dispatched. It yields a table key, or a list whose elements are keys or nested
lists, flattened in order. The referenced lists run **after** `commands`, under
one batch cap. A null or empty value runs nothing. An unknown key is logged and
skipped. An action with `commands_ref` is a typed handler: its
`script_payload` runs only when both `commands` and `commands_ref` are empty.

**Sequential write visibility (`Action.commands`, `COMMAND_TYPE_BATCH`).**
Commands in an action's `commands` list and inside `COMMAND_TYPE_BATCH` run
sequentially in authored order. Batching coalesces subscriber notifications
until `commit_batch()`, while each `COMMAND_TYPE_SET_STATE` updates the live
`StateStore` immediately so a later command's `value_expr` in the same batch
reads the values written by earlier `SET_STATE` commands in that batch.

| Client | Where the table lives | Delta-time `command_key` |
| ------ | --------------------- | ------------------------ |
| Android / iOS | Rust core `StateStore` (`resolve_commands_ref`) | Applied |
| Web | Manifest (`a_` handlers + `e_command_table` data entry) plus runtime delta override map (`setCommandTableEntry` / `removeCommandTableEntry`), read by `Aether.runCommandsRef` | Applied |

On the web, delta-installed entries are typed command data run by the
runtime's command interpreter, never generated JS. They belong to the screen
that received them and are dropped on navigation, as the core replaces its
table per screen.

**Server-sent commands take fixed values only.** A command a server sends at
runtime (a `command_key` entry of a state delta, as proto-JSON or on the wire)
was never compiled from the app's source, so no client has compiled code for
an expression inside it. Every client refuses such a command the same way:

- A command that carries an expression anywhere -- any `Expr` field
  (`SetStateParams.value_expr`, `InvokeHostFunctionParams.args`,
  `Command.once_key`, `EntityField.value_expr`, ...), in itself or in a
  command nested in it -- is dropped whole and logged. The other commands of
  the entry are kept.
- `COMMAND_TYPE_LET` and `COMMAND_TYPE_FOR_EACH` (§18.1) exist only to bind
  expression values, so a server-sent one is always dropped.
- A server resolves what it would have computed before it sends the command:
  the row's id as a literal argument, a value in the host function's opaque
  `payload`. A host function that needs client state reads it in the host app.

The core (`core/src/server_commands.rs`) and the web runtime
(`serverCommandCarriesExpr` in `plugins/actions.ts`) apply the rule;
`conformance/server_commands_test.rs` checks that both name every expression
field a `Command` can reach in `layout.proto`. Commands the compiler emits
(`UIScreen.command_table`, every action) are not server-sent, and their
expressions run on every client.

**List rows.** Inside a list row, `commands_ref` and the `INVOKE_HOST_FUNCTION`
args an action runs (its own and those of the commands `commands_ref` names)
can read the row's loop variables. On Android and iOS, the Rust core writes the
row's variables to `Action.row_scope` (a `LiteralStruct`) when it mounts the
action. The client passes those proto bytes back to the engine at dispatch.
The core ignores any `row_scope` a layout carries. On the web, a command-table
entry is compiled at SSR time outside any row, so its args cannot read row
variables yet.

**`COMMAND_TYPE_INVOKE_HOST_FUNCTION`.** Calls the function the host app
registered under `function_id` (Android `HostFunctionRegistry`, iOS
`HostFunctionRegistry.shared`, web `Aether.host`). Each `args` entry is
evaluated at dispatch. `payload` and `payload_type` are passed through
unchanged (base64 on the web).

- An id with no registered handler is logged and skipped. It is never an
  error.
- On an untrusted route, a function runs only if it was registered with
  `allowUntrusted`.
- A handler may return a `StateDelta`, which the client applies: serialized
  on Android and iOS; on the web a `{operations: [...]}` object, or a promise
  of one.

**`stateValue(key)`.** A CEL function that reads the state key named by its
argument (a dotted path), for keys computed at runtime. A null or empty key
reads `null`; any other key is an ordinary key, never code. On an untrusted
route a `storage.` / `session.` key reads the route's `sandbox.` copy, as an
identifier does. Each evaluation records the keys it actually read and
replaces the binding's subscriptions, so a computed-key binding updates both
when the key expression's inputs change and when the keyed value changes. On
the web this holds for bindings outside list rows; a row re-renders with its
list.

## 9. Run actions and ranges

A `StyledRun` (or a `TruncationIndicator` run) can carry styles and `actions`,
scoped to its UTF-16 range of the text.

- **Ranges on bound text.** When text is state-bound or transformed (`uppercase`,
  `lowercase`, `capitalize`), each run's raw UTF-16 `[start_index, end)` is first
  remapped through any length-changing case transform and then clamped to the
  displayed string's UTF-16 length `L`: `start' = clamp(start_index, 0, L)`,
  `end' = clamp(length > 0 ? start_index + length : L, start', L)`. Empty runs
  (`end' <= start'`) are dropped, and any boundary that lands on a UTF-16 low
  surrogate (`0xDC00..0xDFFF`) snaps outward (`start'` to `start' - 1`, `end'`
  to `end' + 1`) so surrogate pairs are never split.
- **Triggers.** A tap runs the run's first `onTap`, `onPress` or `onClick`
  action. A long press runs its `onLongPress` or `onContextMenu` action, or its
  tap action when it has none.
- **Precedence.** A press on a run with actions belongs to the run (a run's
  tap wins over the element's tap): the text node's own
  handlers don't run for it, for any trigger, nor do ancestors' handlers (no
  bubbling). A touch outside every run with actions reaches the node's own
  handlers.
- **Overlaps.** Compilers keep runs with actions disjoint: where command ranges
  overlap, the last one wins.
- **Dispatch.** Run actions run exactly like node actions: the same trust
  gating, debounce / throttle, `commands_ref` resolution and post-interaction
  state drain. On the web, a run with actions is a `role="button"` element
  activated by click, Enter or Space.
- **Accessibility.** Each run with actions is exposed as an accessibility
  action named by its text (Android and iOS custom actions; a focusable button
  on the web).
- **Bound run fields.** A run with a `binding_id` has fields rewritten by the
  node's `run:<binding_id>:<field>` bindings: `color` (`font_color`, a CSS
  colour or token), `fontSize` (`font_size`, sp) and `attachmentUrl`
  (`attachment.url`). An unset or unparseable colour or size clears the field,
  so the run inherits the node's. Ids are shared by `styled_runs` and
  `truncation_indicator.styled_runs`; the web updates the run element carrying
  `data-ae-run="<binding_id>"` through an `ae-attr` comment with spec
  `run.<binding_id>.<field>`.
- **Bound truncation indicator.** The `truncationText` binding replaces
  `truncation_indicator.text`; its runs keep their ranges over the new text (a
  `length` of 0 runs to its end).

## 10. `$event`

`$event` holds the payload of the event that fired an action. It exists only
while that action's commands are evaluated: `SetStateParams.value_expr`,
`commands_ref`, `once_key`, `ScrollNodeParams.item_index_expr` and
`INVOKE_HOST_FUNCTION` args. It never enters state, bindings never see it, and
it does not outlive the dispatch.

- **Reads.** Compilers emit `$event.<field>` as one dotted identifier, built
  directly as an `Expr` proto (`$` is not legal CEL source text). An unknown
  field reads `null`. Reading `$event` records no state dependency.
- **Capture.** The payload is captured when the gesture happens. A debounced
  action runs with its last event and a throttled one with its first.
- **Native binding.** Android and iOS bind it by appending a serialized
  `LiteralStruct {"$event": {...}}` to the action's `row_scope` bytes before
  handing them to the engine; protobuf merges the two maps.
- **Host functions.** With `InvokeHostFunctionParams.pass_event`, the client
  hands the payload's fields to the host as a serialized `LiteralStruct`
  (`HostFunctionCall.event`; on the web, `call.event` as an object).

Numbers are doubles, lengths are in dp, and offsets run along the logical axis.

| Trigger | Fields |
| ------- | ------ |
| `onChange`, `onInput`, `onSubmit` | `value` (string, number or bool), `checked` (toggles); range `<Slider>` emits `start` and `end` (numbers) on Android, iOS, and Flutter (Web currently fires per-thumb DOM `input`/`change` events with `value`; tracked follow-up). On `<Slider>`, `onInput` fires continuously while dragging (and before `onChange` on a discrete tap, key, or assistive step); `onChange` fires once on commit (release or discrete step). Two-way `input_state_key` / `slider_range_end_key` updates continuously while dragging. |
| `onTap`, `onClick`, `onPress`, `onLongPress`, `onDoubleTap` | `x`, `y` (relative to the node); plus `id`, `kind`, `label`, `callback`, `tooltip` when a `NODE_TYPE_SVG` resolves an `SvgElement.hit_regions` entry (§16.1) |
| `onScroll`, `onScrollStart`, `onScrollEnd` | `scrollX`, `scrollY`, `itemIndex`, `itemCount`, `contentWidth`, `contentHeight` |
| `onVisible`, `onHidden`, `onVisibilityChange`, `onDwellCancel` | `visibleRatio`, `direction` (`"increase"` or `"decrease"`) |
| `onActive`, `onInactive` | `visibleRatio`, `group` |
| `onKeyDown`, `onEnter` | `key` |
| `onAnimationComplete` | `progress` (normalized `[0, 1]`), `playing` (bool) |
| `onDragEnd`, `onSwipe` | the drag (`dx`, `dy`, `velocityX`, `velocityY` in dp/s, `direction`, ...); plus `snapIndex` when the release settles on a snap point (§31.3) |
| `onPinchEnd`, `onRotateEnd` | once each, in that order, when the last pointer lifts: `scale`, `rotation` (degrees; the values the keys settle on), `focalX`, `focalY` (node-local dp) (§31.4) |

## 11. Visibility

`onAppear` and `onDisappear` mean mount and unmount on every client. Viewport
entry is `onVisible`.

- **Visible ratio.** The visible area of the node's border box divided by its
  area. Visible means inside the window after clipping by every ancestor scroll
  or overflow-clip viewport (W3C IntersectionObserver with `root = null`). A
  node with zero area has ratio 1 while it is inside the clip, else 0.
- **Thresholds.** `r = Action.intersection_ratio` (default 0) and
  `r' = Action.intersection_exit_ratio`, which defaults to `r` and is clamped
  to at most `r` (so the pair is a hysteresis band).
  - The node **enters** (an INCREASE crossing) when its ratio reaches `r` or
    more. With `r = 0`, it enters on any visible pixel.
  - An entered node **leaves** (a DECREASE crossing) when its ratio drops below
    `r'`. With `r' = 0`, it leaves at exactly 0.
  - Clients evaluate on layout and scroll changes, at most once per frame. The
    first measurement after mount counts as coming from ratio 0. Unmounting is
    not a crossing: it cancels a pending dwell and fires nothing.
  - The reference is `core/src/visibility.rs` (`crossing`, `CROSSING_VECTORS`).
- **Triggers.**
  - `onVisible` fires on its crossing, INCREASE by default. `onHidden` fires on
    DECREASE by default. `Action.intersection_direction` overrides the default.
  - `onVisibilityChange` fires on every entered/exited flip, with
    `$event.direction`.
  - With `dwell_ms > 0`, `onVisible` fires only after the node has stayed
    entered for `dwell_ms`. If it exits first, `onDwellCancel` fires instead.

### 11.1 Lifecycle scopes

`UIScreen.lifecycle_scopes` carries the mount and unmount of component
instances, decided by state rather than by views. Each `LifecycleScope` has a
`guard` (absent: always true), a `depth`, and `on_mount` / `on_unmount`
action lists. A scope is **mounted** while its guard is truthy.

- **Load.** After `initial_state` (and any restored or seeded state) is applied
  and derivation has run, and before the screen first renders, mount every
  scope whose guard is truthy, shallowest first.
- **Transactions.** After each state transaction (a typed command, a two-way
  bind, an RPC or stream delta, a script write) and its derivation, evaluate
  every scope's guard. Unmount the scopes whose guard turned false, deepest
  first, then mount the scopes whose guard turned true, shallowest first. This
  happens inside the transaction: the transaction's result is not rendered
  before the scopes' actions ran.
- **Mount / unmount.** Mounting runs `on_mount` in order; unmounting runs
  `on_unmount` in order. Writes those actions make are part of the same
  transaction and are followed by another evaluation of the guards, until no
  guard changes (a client may stop after 8 passes and log it).
- **Watchers.** A scope's `watchers` are its reactive effects
  (`useEffect(fn, [deps])`). When the scope mounts, record each watcher's
  `deps` values, run its `on_mount`, then each watcher's `commands`. When it
  unmounts, run each watcher's `on_cleanup` (if it ran), then its
  `on_unmount`. After the unmounts and mounts of a pass, re-evaluate the deps
  of every watcher of a scope that stayed mounted; when any value changed
  (deep equality; a dep that fails to evaluate is null), run its `on_cleanup`,
  record the new values, and run its `commands`. The deps of a mounting scope
  are recorded before its `on_mount` actions run, so if those actions change
  them the next pass re-runs the watcher, as React re-runs an effect whose
  dependencies the mounting render's effects changed. Watcher runs are part of
  the pass and its bound.
- **Leaving the screen.** Run only the script actions of the live scopes'
  `on_unmount` (actions without commands), deepest first. Their commands --
  state resets, watcher cleanups -- are not run: the screen's store is being
  replaced. Every timer the screen started is cancelled (§11.2).
- **Clients.** Every client implements this: the web in its `hooks` runtime
  plugin (`client/web/runtime/src/plugins/hooks.ts`), and Android, iOS, and
  Flutter through the core. The reference is `core/src/lifecycle.rs`: it holds
  the scope table of the screen a viewport shows (restored with a cached
  template archetype, nothing mounted), evaluates the guards (absent: true; one
  that fails to evaluate: false), and orders a pass (unmounts deepest first,
  then mounts shallowest first, declaration order within a depth).
  `LIFECYCLE_VECTORS` pins it, and the Kotlin, Swift, and Dart
  (`m1_widget_and_layout_test.dart`, `route_interaction_test.dart`) tests replay
  the table through the native pass API
  (`AetherHostState::lifecycle_pass` / `lifecycle_leave`). The native clients
  run what a pass returns -- typed commands through their action dispatcher,
  scripts on the script thread, synchronously and in order -- then derivation,
  then the next pass.

The compilers emit a scope per component instance that has mount work: its
mount effects (`useEffect(fn, [])`: typed commands when the setup has a typed
form and returns no cleanup, else script actions calling the module's wrapper
and teardown), the dynamic initializers of its state (a typed `SetState` of
`key ?? init`, or a script initializer, in declaration order), and, for an
instance rendered under a condition, its state's reset (`SetState` back to the
literal initial value, or null). Bindings of an instance rendered under a
condition read `key ?? init`, so a render never shows a value from a previous
mount. Instances inside repeater rows have no scope yet; their mount effects
stay `onAppear` / `onDisappear` actions on the row's node.

A mount effect that starts one timer and returns the cleanup that clears it
(`const id = setInterval(fn, ms); return () => clearInterval(id)`, or
`setTimeout` / `clearTimeout`) is typed too: a `SET_TIMER` with an id unique
to the instance on mount, its `CANCEL_TIMER` on unmount. A reactive effect
(`useEffect(fn, [deps])`) becomes a watcher when each dependency lowers to an
expression (a module function or state setter never changes and is left out)
and the setup is typed in the same way; otherwise it is AE2107. An effect with
no dependency array is AE1002.

### 11.2 Timers

`COMMAND_TYPE_SET_TIMER` starts a timer (`SetTimerParams`), and
`COMMAND_TYPE_CANCEL_TIMER` cancels one by id.

- **Interval.** `interval_ms_expr` (evaluated at dispatch) when set, else
  `interval_ms`, clamped to at least 0. Untrusted screens get the minimum
  delay of `DELAYED`, and a repeating timer waits at least 4 ms.
- **Runs.** After the interval the timer dispatches `commands` in order, one
  level deeper than the command that started it (as `DELAYED` does), under the
  same trust and batch cap. With `repeat` (`setInterval`) it runs again every
  interval until cancelled; without it, once.
- **Ids.** `timer_id_expr` (evaluated at dispatch) when set, else `timer_id`.
  Starting a timer with a non-empty id first cancels the active timer with that
  id, so restarting is idempotent. An empty id is anonymous: only leaving the
  screen cancels it. `CANCEL_TIMER` with an id that is not active does
  nothing.
- **Screen.** Timers belong to the screen that started them. Leaving it (a
  navigation that replaces it, or the canvas going away) cancels them all.
- **Clients.** The web `actions` plugin (`Aether.setTimer` / `cancelTimer` in
  `client/web/runtime/src/plugins/actions.ts`), Android (`ScreenTimers` in
  `ActionDispatcher.kt`), and iOS (`ActionScheduler.startCommandTimer`).

## 12. Once

`Action.once` makes an action fire at most once.

- Without `once_key`, the scope is the **node instance**: per screen mount, and
  per repeater row.
- With `once_key`, the key is evaluated at dispatch (row scope and `$event`
  bound). Each distinct key fires once for the **app session**, across
  screens. The set of used keys is capped at 10 000 entries,
  oldest first out.
- `once` is checked before debounce and throttle. An action is marked as fired
  only when it actually runs: a dispatch that a rate limit, the trust gate or a
  failed evaluation drops does not use it up.

## 13. Scroll views

- **Logical items.** The scroll view's content items in authored order, with a
  single wrapper STACK unwrapped and repeater instances spliced in. Planner
  placeholders and headers are not items.
- **Index scroll.** `ScrollNodeParams.item_index_expr` (evaluated with the row
  scope and `$event`), else `item_index`, clamped to `[0, count - 1]`. When
  either is set, the offset fields are ignored. `align` defaults to the snap
  alignment, else `start`. A row that is not mounted is revealed first.
- **Auto-advance.** With `auto_advance_interval_ms > 0`, the target scroll view
  scrolls to the item, then one item further every interval. After the last
  item it wraps to 0 if `auto_advance_loop`, else stops. A user drag cancels it
  unless `auto_advance_cancel_on_interaction` is false. A later `SCROLL_NODE`
  on the same target replaces it, and unmount stops it.
- **Snap.** When a fling or drag ends, the item whose start, centre or end
  (`scroll_snap_mode`) is nearest the viewport's matching edge or centre is
  aligned to it. With `SCROLL_SNAP_DECELERATION_UNSPECIFIED`, a fling moves at
  most one item. With `NORMAL`, the fling decays freely, then snaps.
- **Fade.** The content is masked by a gradient along the scroll axis, from
  transparent to opaque over `scroll_fade_start_dp` at the leading edge and
  `scroll_fade_end_dp` at the trailing edge. Logical edges flip in RTL on a
  horizontal scroll.
- **Active item.** With snap CENTER, the item that intersects the viewport
  centre. Otherwise, the first item from the leading edge that is at least
  partly visible. When no item is visible, -1. The scroll view writes it to
  `scroll_active_item_state_key` when it changes, at most once per frame while
  scrolling.
- **Scroll-linked state.** `UINode.scroll_offset_key` and
  `scroll_progress_key` name state the scroll view writes directly, at most
  once per frame while the offset changes and once when it mounts. The write
  is a state write, never an action dispatch, so it records no history and
  runs no handlers. The offset is in dp along the logical axis: the leading
  edge is 0 and it grows toward the logical end, so in RTL a horizontal
  scroll starts at its right edge. Each platform converts its own convention
  (`logical_scroll_position`: Compose and Flutter positions are already
  logical, the web's `scrollLeft` runs negative, SwiftUI geometry is
  measured from the physical left edge). The offset is clamped to
  `[0, extent]` with `extent = max(content - viewport, 0)`: overscroll
  (rubber band, stretch) is not reported. Progress is `offset / extent`, 0
  when nothing scrolls. Offsets round to 0.1 dp and progress to 4 decimals,
  so platforms agree. A lazy list that keeps no absolute offset (Compose's
  `LazyListState`) caches each row's size, per item key, when the row is laid
  out, and counts the rows above the viewport at those sizes; rows never laid
  out count at the mean measured size, and both ends are exact
  (`lazy_list_offset`, `LAZY_OFFSET_VECTORS`).
  Bindings that read these keys, directly or through derived values, must be
  paint-only (opacity, transform, colors): one that changes layout or text
  would relayout every frame and could move the scroll content under the
  offset it reads. The same holds for the indirect style paths: a computed
  class list (`class_expr`), a class toggled by a command that reads the
  value, and a bound flag (disabled, checked, selected, invalid) all pick a
  `style_switch` case whose style set can change layout. The compilers
  report any such read as `AE1106`.
  On the web, an `opacity` or `transform` style override that reads exactly
  one of these keys (written by exactly one scroll view) is also rendered as
  a scroll-driven CSS animation on that scroll view's named `scroll-timeline`,
  inside `@supports (animation-timeline: scroll())`: the SSR samples the
  expression over the key's range (0..1 for progress; for an offset, until
  the value settles, or linearly to 100000 dp when it never does) and emits
  the fewest keyframes within 0.2% of it. Supporting browsers then run it on
  the compositor, with or without script; the runtime still writes the state
  (CSS animations override its inline values), and elsewhere nothing changes.
  Expressions that do not reduce to at most 48 keyframes of one shape stay
  the runtime's.
- **Collapsing header.** `UINode.collapsing_header` on a container whose
  children are a header and then a vertical scroll view makes the header a
  top app bar that collapses with that scroll view's scroll, drawn
  with each platform's own app bar (Material 3 `LargeTopAppBar` /
  `MediumTopAppBar` / `TopAppBar` with the matching scroll behavior on Android;
  on iOS, the native `.navigationTitle` + `.navigationBarTitleDisplayMode(.large)`
  / `.inline` + `.toolbar` bar when the container is the root of a frame inside
  the host `NavigationStack`, its title is a TEXT node, and its behavior is
  exit-until-collapsed or a pinned small bar, and the drawn large-title bar
  everywhere else; a header in the target platform's app-bar style drawn over
  the scroll view using Aether theme tokens on Flutter; a sticky header on the
  web). When `leading` is true (and the header has at least two children), the
  header's first child is the leading item (Material 3 `navigationIcon`, iOS
  leading toolbar item, Flutter/web toolbar start), its second child is the
  title, and the rest are trailing actions; otherwise the header's first child
  (or the header itself when it is a TEXT) is the title and the rest are
  trailing actions. The title is set in the platform's app-bar typography
  (large when expanded, toolbar-size when collapsed). The header node's own
  style is not drawn (the platform draws the bar); its children's are. Without
  that shape (fewer than two children, a second child that is not a vertical
  scroll view, or `leading` with fewer than two header children) the config is
  ignored and the container renders as usual.
  - **Headless layout.** The layout solver (`computed_solve`) lays out a
    collapsing-header container as an overlay at rest: the header spans the
    container width at the expanded height (Material 3 or iOS metrics) over the
    scroll view, whose content is inset at the top by the same height.
  - **Metrics.** Each platform's own `(expanded, collapsed)` heights in dp:
    Material 3 `(152, 64)` large, `(112, 64)` medium, `(64, 64)` small, on
    Android, non-Apple Flutter targets and non-Apple web; iOS `(96, 44)`
    large and medium (a 44 dp bar plus a 52 dp large title; iOS has no medium
    title), `(44, 44)` small, on iOS, Apple Flutter targets and Apple web
    (`platform_style`).
  - **Height.** With `EXIT_UNTIL_COLLAPSED` (the default) the visible height
    is `clamp(expanded - offset, collapsed, expanded)`, where `offset` is the
    logical scroll offset: the header collapses first as the content scrolls
    toward the end and expands again only as it returns to the top. The
    content moves exactly with the finger: it starts below the expanded
    header and scrolls under the collapsing one (Android consumes the scroll
    in the header through nested scrolling to the same effect). With
    `ENTER_ALWAYS` the height is the previous height minus the scroll delta,
    in `[min, expanded]`, and never less than `expanded - offset`, where `min`
    is `collapsed` for a large or medium header (Material 3's two-row bars
    keep their toolbar row) and 0 for a small one (it scrolls away): it
    collapses toward the end and comes back on any reverse scroll. With
    `PINNED` it never changes.
  - **Collapsed fraction.** `(expanded - height) / (expanded - min)`, where
    `min` is the smallest height above, clamped to `[0, 1]` and
    rounded to 4 decimals; 0 when the header cannot collapse. The client
    writes it to `collapsed_fraction_key` like a scroll-linked key: on mount,
    then at most once per frame while it changes, never as an action, and
    only paint-only bindings may read it (`AE1106`). The key is two-way: an
    app write of `0` expands the header and `1` collapses it with the
    platform's animation (scrolling to `0` or `min(expanded - collapsed, extent)`
    for `EXIT_UNTIL_COLLAPSED`, animating the bar height for `ENTER_ALWAYS`,
    animating `heightOffset` on Android; reduced motion jumps). Any other
    value, an already-settled header, or `PINNED` is ignored.
  - **Snap.** Unless `snap` is false, a header left part-way when scrolling
    stops settles to the nearer end: expanded when the fraction is below 0.5,
    else collapsed (or hidden). For `EXIT_UNTIL_COLLAPSED` the content scrolls
    to 0 or to `expanded - collapsed`, so the height still follows the offset.
  - **Accessibility.** The header is a heading landmark: the title is read as
    a heading, and the actions stay in reading order after it. Reduced motion
    makes a snap jump instead of animate.
  - **Source lowering.** TSX: `<CollapsingHeader variant behavior snap leading id>`
    around the header (`<AppBar>`) and the `<ScrollView>`;
    `useCollapsedFraction('id')` reads the fraction. A malformed one (not a
    header then a vertical scroll view, `leading` with fewer than two header
    children, or an unknown variant or behavior) is `AE1108`. Compose: a
    `Scaffold` whose `topBar` is a `LargeTopAppBar` / `MediumTopAppBar` /
    `TopAppBar` with `scrollBehavior =
    TopAppBarDefaults.exitUntilCollapsedScrollBehavior()` (or
    `enterAlwaysScrollBehavior()` / `pinnedScrollBehavior()`;
    `snapAnimationSpec = null` turns the snap off; `navigationIcon` lowers to
    `leading`); its content becomes the scroll view and
    `scrollBehavior.state.collapsedFraction` the fraction. SwiftUI: a
    `NavigationStack` whose body is a `ScrollView` with `.navigationTitle`
    (large, exit-until-collapsed) or `.navigationBarTitleDisplayMode(.inline)`
    (small, pinned), with leading `.toolbar` items in `leading` and trailing
    items as actions. Flutter: a `CustomScrollView` whose first sliver is
    `SliverAppBar.large` / `.medium` / `SliverAppBar` (`leading`, `pinned`,
    `floating`, `snap`); the other slivers are the content.
  - **Reference.** `common/src/collapsing_header.rs` (`header_metrics`,
    `header_height`, `collapsed_fraction`, `snap_height`, `snap_offset`,
    `fraction_request`), pinned by
    `conformance/testdata/collapsing_header_vectors.json`.
- **Scroll transition.** `UINode.scroll_transition` on a descendant of a
  scroll view is a paint-only effect applied as the node enters and leaves the
  nearest enclosing scroll view's viewport (SwiftUI's `.scrollTransition`
  with its interactive configuration). Its phase is 0 while the node is fully
  visible along the scroll axis, or covers the viewport; it runs linearly to
  -1 as the node is hidden past the leading edge and to +1 past the trailing
  edge, by the hidden fraction of `min(node length, viewport length)`
  (logical axis, so RTL horizontal leads on the right). Each property is
  interpolated from its identity (opacity 1, scale 1 about the center,
  offset 0 dp, rotation 0 degrees clockwise about the center) at phase 0 to
  that edge's `ScrollTransitionEffect` value at |phase| 1; an unset property
  keeps its identity. Clients evaluate it from the node's laid-out position
  at most once per frame. It writes no state, runs no handlers, and leaves
  layout and the accessibility tree alone. With reduced motion
  only opacity applies. Outside a scroll view it does nothing. Android
  computes it from the node's and the scroll view's window positions in a
  draw-phase layer; iOS uses SwiftUI's own `.scrollTransition` phase;
  Flutter computes it from the enclosing `Scrollable`'s viewport each scroll
  frame; the web runs it as a CSS
  view-timeline animation (`animation-timeline: view()`, entry and exit
  ranges) where supported and draws the identity elsewhere.
  - **Sources.** SwiftUI: `.scrollTransition { content, phase in ... }` whose
    effects use `phase.isIdentity ? identity : value` (both edges) or
    `phase.value * k` (signed: `-k` leading, `k` trailing) for `.opacity`,
    `.scaleEffect`, `.offset(x:y:)` and `.rotationEffect(.degrees(...))`.
    JSX: `scrollTransition={{ opacity, scale, offsetX, offsetY, rotation }}`
    (both edges) or `{{ leading: {...}, trailing: {...} }}`. Anything else is
    `AE1109`. Compose and Flutter have no equivalent API.
  - **Reference.** `scroll_transition_phase` and `scroll_transition_value` in
    `core/src/scroll_primitives.rs`, pinned by
    `SCROLL_TRANSITION_PHASE_VECTORS` and `SCROLL_TRANSITION_VALUE_VECTORS`.
- **Reference.** `core/src/scroll_primitives.rs` (`active_item`, `align_offset`,
  `next_auto_advance`, `scroll_link`, `logical_scroll_position`) with its
  vectors (`SCROLL_LINK_VECTORS`, `SCROLL_LINK_RTL_VECTORS`);
  Android (`ScrollPrimitives.kt`), iOS (`ScrollPrimitives.swift`), Flutter
  (`scroll_primitives.dart`) and the web (`scroll_views.ts`) mirror
  it. A horizontal scroll view with snap, an active-item key or a scroll
  trigger renders its logical items as the scroll's direct items: a single
  wrapper STACK's gap becomes the spacing and its padding the content padding
  (its background is not drawn natively; the web keeps the wrapper element).
  Vertical scroll views do the same unless they must stay eager.
- **Triggers.**
  - `onScrollStart` fires on the first user drag.
  - `onScroll` fires at most once per frame while the offset changes.
  - `onScrollEnd` fires when scrolling settles, after any snap.

## 14. Dialog presentation

- `dialog_presentation = BOTTOM_SHEET` presents a `NODE_TYPE_DIALOG` as a sheet
  anchored to the bottom edge, with a drag handle.
  - Its initial height is `dialog_sheet_peek_fraction` of the window, or its
    content height (capped at the window) when that is unset. The user can drag
    it to full height.
  - `dialog_dismissible` controls swipe-down and scrim taps. `dialog_modal`
    controls the scrim and input blocking. `dialog_scrim_opacity` overrides the
    platform scrim.
- `UNSPECIFIED` and `MODAL` are the centred dialog.
- `dialog_auto_dismiss_ms > 0` closes the dialog that long after it opens.
- `DIALOG{open = false, target_node_id = ""}` with a `presentation` closes the
  top-most open dialog with that presentation. Without one, it does nothing.
  An empty target never shows an alert.

## 15. Visibility groups

A visibility group elects at most one active node: one playing video, one
highlighted section.

- **Membership.** A node joins group `Action.visibility_group` (`""` is the
  default group) when it has an `onActive` or `onInactive` action. Its enter
  ratio is `intersection_ratio`. Its exit ratio is `intersection_exit_ratio`,
  or the enter ratio when unset.
- **Effective visibility.** The visible ratio (§11), after also clipping by the
  host's occlusion insets (an app bar, a miniplayer).
- **Election.** Runs at most once per frame after a candidate moves, appears or
  disappears.
  - A candidate is eligible when its effective ratio is at least its enter
    ratio.
  - The default comparator prefers the topmost, then the leading-most
    (leftmost in LTR) effective visible rect.
  - The active node keeps the slot until its effective ratio drops below its
    exit ratio, or until a different eligible candidate is more prominent.
  - On a change, `onInactive` fires on the old node before `onActive` fires on
    the new one. Unmounting the active node fires its `onInactive`, except
    when the whole viewport is torn down.
- **Dwell.** An `onActive` action with `dwell_ms > 0` fires after the node has
  been active that long. Losing the slot first cancels it.
- **Scope.** Groups span every Aether viewport in a visibility domain. The
  default domain is the process.
- **Host controls** (SDK API):
  - `setOcclusion(edge, px, id)`;
  - `setGroupEnabled(group, enabled)`: a disabled group still elects but
    dispatches nothing, and re-enabling it dispatches `onActive` for the
    current winner;
  - `setComparator(group, fn)`;
  - `activeNode(group)`.
- Each SDK keeps one process-wide domain (Android `VisibilityGroups`, iOS
  `VisibilityGroups.shared`, web `Aether.visibility`). The reference
  election is `core/src/visibility.rs` (`elect`, `group_election_vectors`).
- On the web, candidates are measured against the window, clipped by every
  ancestor that clips its overflow, when the election runs (one animation
  frame after a scroll, resize or membership change). Every client clips by
  enclosing scroll viewports (iOS through the `aetherScrollViewport`
  environment).
- A canvas or screen teardown removes its members silently (Android
  `AetherHostState.close`, iOS `removeCanvas`, web: the member's screen is gone
  too); a single member unmounting while active fires `onInactive`.

## 16. SVG vector animation, scrubbing, playback control & path morphing

A `NODE_TYPE_SVG` root (`SvgElement.type == SVG_ELEMENT_TYPE_SVG`) with child
SMIL `<animate>` / `<animateTransform>` nodes (`SVG_ELEMENT_TYPE_ANIMATE`,
`SVG_ELEMENT_TYPE_ANIMATE_TRANSFORM`) has a natural composition duration
`comp_dur_ms` equal to the maximum `begin_ms + dur_ms` of its descendant
animations.

- **Path (`d`) & Points (`points`) morphing.** When `calc_mode` is not
  `SVG_CALC_MODE_DISCRETE` and two adjacent `values` keyframes on `d` share an
  identical SVG command sequence (`M`, `L`, `H`, `V`, `C`, `S`, `Q`, `T`, `A`,
  `Z`, case-preserving) and parameter counts, every coordinate is linearly
  interpolated by the segment's eased progress `t` (arc flags `large-arc-flag`
  and `sweep-flag` step at `t = 0.5`). Likewise, `points` keyframes with equal
  numeric token counts interpolate each coordinate linearly. Incompatible
  command sequences fall back to discrete stepping.
- **Active sub-range.** `progress_start` (default `0.0`) and `progress_end`
  (default `1.0`), clamped to `[0.0, 1.0]` with `start <= end`, restrict
  playback to `[start * comp_dur_ms, end * comp_dur_ms]`.
- **Scrubbing (`progress`).** When `SvgElement.progress` is present and
  evaluates to a finite number $p$, the composition is scrubbed to normalized
  progress $\text{clamp}(p, \text{start}, \text{end})$ (`t_ms = p_clamped *
  comp_dur_ms`) and the continuous frame clock does not advance it.
- **Playback state (`playback_state`) & speed (`playback_speed`).**
  - `playback_state` evaluates to `"playing"` (or `1` / `true`, the default
    when unset), `"paused"` (or `2` / `false`), or `"stopped"` (or `3`, or `0`
    / `"unknown"`). The enum spellings `"PLAYBACK_STATE_PLAYING"`,
    `"PLAYBACK_STATE_PAUSED"`, ... are accepted too.
  - The playback runs on a per-SVG clock that advances only while the SVG is
    actively playing (playing, not scrubbed, speed not 0, onscreen, tab
    visible, no reduced motion). So `"paused"` (and speed `0`) freeze the
    current frame and a later `"playing"` resumes from it.
  - `"stopped"` rests at the start of the active range (`progress_start` when
    `speed >= 0`, `progress_end` when `speed < 0`) and resets the clock, so a
    later `"playing"` starts over. Native clients learn this from the `AE2D`
    header bit `AE2D_FLAG_ANIMATION_STOPPED`.
  - `playback_speed` (default `1.0` when unset) is the playback's rate: each
    frame moves it by `dt * speed` (normalized by the composition duration),
    integrated at the speed in effect during that interval. So changing the
    speed, or its sign, continues from the current frame; a negative speed
    plays toward `progress_start`, starting from `progress_end` when the
    playback has not been placed yet. Playing after a `progress` scrub
    continues from the scrubbed frame. (The core keeps one playback per SVG
    node in the viewport; the web runtime keeps the same state per element.)
- **Completion (`onAnimationComplete`).** When a finite (non-indefinite,
  i.e. not looping)
  playback reaches the end of its active range (`progress_end` for `speed >= 0`,
  `progress_start` for `speed < 0`), or when a scrubbed `progress` reaches the
  end of the active range, the `NODE_TYPE_SVG` dispatches `onAnimationComplete`
  once per completion edge with `$event.progress` (normalized `[0.0, 1.0]`) and
  `$event.playing` (`bool`). A looping animation fires it at the end of every
  pass through the active range; native
  clients see each pass as a change of the `AE2D` header's loop counter
  (flag bits 4..7, mod 16), which `"stopped"` resets.
- **One playback model.** The playback above is not SVG-specific: native view
  packages with `"playback": true` (native_views/README.md §6.4, e.g.
  `@aether/lottie`) drive their players from the same model with the same
  props (`progress`, `progressStart`, `progressEnd`, `playbackSpeed`,
  `playbackState`, `loop`) and the same completion rules. It is implemented by
  the core (`core/src/playback.rs`, which the SVG path uses), the web
  runtime (`playback.ts`), Android and iOS (`Playback`), and all
  four run `conformance/testdata/playback_corpus.json`. For a package the
  playback state defaults to `"stopped"` when unset.

### 16.1 SVG hit regions

A `NODE_TYPE_SVG` root (`SvgElement.type == SVG_ELEMENT_TYPE_SVG`) may carry
`SvgElement.hit_regions` (`SvgHitRegion {id, kind, label, x, y, width, height,
callback, tooltip, polygon, stroke_slop, from_id, to_id}`) in the root SVG's
`view_box` coordinate space (or 1:1 user units when `view_box` is absent or
non-positive), mapped to and from the rendered viewport using
`preserve_aspect_ratio` (default `"xMidYMid meet"`). Each region has a bounding
rectangle and, optionally, an exact outline inside it: `polygon` is a flat
`[x0, y0, x1, y1, ...]` list.

- **Containment.** A region contains `(sx, sy)` when it has positive area
  (`width > 0` and `height > 0`), the point is inside its rectangle
  (`x <= sx <= x + width` and `y <= sy <= y + height`), and:
  - with `stroke_slop > 0` and an even `polygon` length of at least 4, the
    point is within `stroke_slop` of a segment of the open polyline
    (no closing segment);
  - otherwise, with an even `polygon` length of at least 6, the point is inside
    the closed polygon by the even-odd rule (a ray toward `+x` crosses edges
    `(i, j = i - 1)` where `(yi > sy) != (yj > sy)` and
    `sx < (xj - xi) * (sy - yi) / (yj - yi) + xi` an odd number of times);
  - otherwise (empty or malformed `polygon`) the rectangle is the shape.
- **Tap resolution.** When `hit_regions` is non-empty, a primary tap at local
  viewport point `(vx, vy)` maps to `(sx, sy)` in `view_box` coordinates and
  selects among the regions containing `(sx, sy)`:
  1. Rank: any region with `kind` other than `"edge"` and `"subgraph"` beats
     a region with `kind == "edge"`, which beats a region with
     `kind == "subgraph"`.
  2. Smaller area beats larger area. A region's area is its polygon's shoelace
     area, or its polyline's length times `2 * stroke_slop`, or (with no
     outline, or when that is not positive) `width * height`.
  3. Ties break in favor of the later region index (topmost paint order).
- **Dispatch & background suppression.** A matched region dispatches the node's
  primary tap action (`onTap` / `onPress` / `onClick`, or link navigation) with
  `$event` bound to `{id, kind, label, callback, tooltip, from, to, x, y}`
  (`from` / `to` are `from_id` / `to_id`, empty unless `kind == "edge"`).
  Tapping outside every hit region does **not** fire `onTap`. When `hit_regions` is
  empty, whole-node `onTap` behaves like any other node.
- **Accessibility.** Each positive-area hit region is exposed as an accessible
  interactive control (`button` role, accessible name `label` when non-empty,
  else `"<from_id> → <to_id>"` for an edge with both ids, else `id`;
  hint/tooltip `tooltip` when non-empty) positioned at its mapped
  viewport bounds (the rectangle, whatever the outline) and activatable by
  keyboard or screen reader.

## 17. Declarative transitions

An `AnimationTrack` with any of `transition_on_change`, `animate_on_mount` or
`animate_on_unmount` set is a **transition track**. Transition tracks are not
keyframe animations: clients never play them through the keyframe / trigger
paths (`AnimationConfig.repeat_mode`, `direction`, `trigger_state_key` and the
track's `stops` are ignored for them), and a node whose tracks are all
transition tracks has no keyframe animation at all. The reference math is
`core/src/transitions.rs`, with vectors in
`conformance/testdata/transition_vectors.json` replayed by the Rust, Kotlin
and Swift tests. A source format's transition properties lower onto these
tracks, one track per scalar axis.

1. **Timing.** For a transition track *i* on a node:
   - `duration_i` = `track.duration_ms` if > 0, else `animation.duration_ms`
     if > 0, else `layout_style.transition_duration_ms` if > 0, else 1000.
   - `delay_i` = `track.delay_ms` if > 0, else `max(0, animation.delay_ms)`.
   - `curve_i` = `track.curve` if non-empty, else `animation.curve` if
     non-empty, else `"ease-in-out"`.
2. **Curves.** Keywords have their **CSS** definitions on every client:
   `linear` = (0, 0, 1, 1), `ease` = (0.25, 0.1, 0.25, 1), `ease-in` =
   (0.42, 0, 1, 1), `ease-out` = (0, 0, 0.58, 1), `ease-in-out` =
   (0.42, 0, 0.58, 1). Underscore and camelCase spellings (`ease_in_out`,
   `easeInOut`) are accepted. `cubic-bezier(x1, y1, x2, y2)` clamps `x1` and
   `x2` to [0, 1]; `y1` and `y2` are unconstrained (overshoot). An unknown
   curve is `ease-in-out`. Sampling solves `x(u) = t` by Newton-Raphson
   (8 iterations) with a bisection fallback (ε = 1e-6) and returns `y(u)`.
   Named curves such as Material's standard curves are written as explicit
   `cubic-bezier(...)` by the compiler, so they are exact everywhere.
3. **Values.** A track animates one scalar of the node's **presented** value,
   in the units of the matching style: `OPACITY` (0..1), `TRANSLATION_X/Y`
   (dp), `SCALE`, `SCALE_X/Y` (factor), `ROTATION_DEG` (degrees),
   `BACKGROUND_COLOR` and `TEXT_COLOR` (color; change transitions only,
   `enter_from` / `exit_to` do not apply; `TEXT_COLOR` animates CSS `color`:
   the color a text node draws, its own or a hovered / pressed one that
   reaches it. As CSS `color` inheritance does, a track also animates the
   text nodes below it that inherit their color through it: their own color
   unset, and the track's node at or below the nearest ancestor setting a
   color. A variant button resets the color its label inherits, so an outer
   track stops there. CSS `transition: all 300ms` lowers to the node-level
   `transition_duration_ms` plus a `TEXT_COLOR` track with its timing, so
   `color` animates natively as it does on the web. A stylesheet class's
   `transition` writes the same tracks into the class's `animation`, which a
   node without an `animation` of its own takes. As in CSS, the classes'
   keyframe `animation` and their `transition` cascade separately and run
   side by side: a property the keyframes animate stays theirs, and a delayed
   keyframe animation takes no transition tracks (they would inherit its
   delay). A `0s` transition writes no track. A class's `transition` overrides
   a lower class's whole transition, as in CSS: `transition: none`, or one
   naming only untracked properties, leaves no transition tracks. Natively only `TEXT` nodes
   follow an ancestor's track
   (an input's text, icons, list markers, and colors baked into inline runs
   change at once)), and `BOUNDS_*` (dp,
   item 7). The **resting value** is what the node shows without the
   transition: its resolved `layout_style` (opacity, transform, background,
   text color) or, for `BOUNDS_*`, its
   laid-out frame. `SCALE` drives both axes. An unset `enter_from` /
   `exit_to` is 0. With `enter_from_fraction` / `exit_to_fraction`, a
   `TRANSLATION_X/Y` endpoint is instead an offset from the resting
   translation by that fraction of the node's own laid-out border-box width /
   height (`translateY(100%)` slides in from one full height below where the
   node rests, a resting `%` translate included), resolved against the size
   when it is drawn. Change transitions of the track stay in dp.
4. **Phases.**
   - *Mount.* When the node becomes visible (it is rendered for the first
     time, including a screen's first paint, or `hidden` turns false), each
     `animate_on_mount` track starts at `enter_from` and animates to its
     resting value. On the web the server-rendered markup animates on first
     paint (`@starting-style`) without waiting for the runtime.
   - *Change.* While the node is visible, when the resting value of a
     `transition_on_change` track changes, the track animates from its
     **current presented value** (an in-flight transition is re-targeted,
     not restarted) to the new resting value. A property with no transition
     track keeps the node-level `transition_duration_ms` behavior.
   - *Unmount.* When a visible node's `hidden` becomes `true` (via a
     `conditional_render` binding or a `hidden` attribute binding) and the node
     has at least one `animate_on_unmount` track, the node remains mounted at
     its pre-hide layout box while each `animate_on_unmount` track animates from
     its current presented value to `exit_to` (default `0`). While exiting:
     - Pointer / touch hit-testing on the exiting subtree is disabled
       (`pointer-events: none` / inert).
     - Accessibility semantics on the exiting subtree are suppressed
       (`aria-hidden="true"` / `hideFromAccessibility` /
       `.accessibilityHidden(true)`).
     - When the last started `animate_on_unmount` track finishes, the node is
       removed from display (`display: none` / omitted from composition) and
       `onTransitionComplete` dispatches with `$event.phase = "unmount"`.
     - **Re-show cancellation.** If `hidden` becomes `false` again before the
       unmount batch finishes, the exit retention and pending unmount completion
       are cancelled immediately, hit-testing and accessibility are restored,
       and the tracks re-target back to their resting values from their current
       in-flight presented values.
   - A track whose start value equals its target value does not start.
5. **Completion.** A node with an `onTransitionComplete` (or
   `onTransitionEnd`) action dispatches it once when the last **started**
   track of a batch settles, i.e. `max(delay_i + duration_i)` over the started
   tracks after the batch began. A batch that starts nothing dispatches
   nothing (only a node with a running transition completes). A
   change that arrives while a batch is running joins it: only the joined
   batch's end dispatches. `$event.phase` is `"mount"`, `"change"` or
   `"unmount"` (the phase that started the latest track of the batch).
   A `BACKGROUND_COLOR` or `TEXT_COLOR` track joins a batch when the color
   the node's style resolves to changes (its base color: a hover / pressed
   color change animates but joins no batch natively).
6. **Reduced motion.** Under the platform's reduced-motion setting durations
   are 0 (presented values jump to their targets), and completion still
   dispatches, on the next frame, so command chains never stall.
7. **Bounds (`BOUNDS_X/Y/WIDTH/HEIGHT`).** `BOUNDS_X` and `BOUNDS_Y`
   (with `point_value.{x, y}` or `float_value` endpoints) animate the node's laid-out `(x, y)` origin
   relative to its parent's content box (inside the parent's border and
   padding, where the parent places its children), in dp; `BOUNDS_WIDTH` and
   `BOUNDS_HEIGHT` (with
   `size_value.{width, height}` or `float_value` endpoints) animate the node's
   laid-out `(width, height)` frame (dp), with children laid out at the final
   target size and clipped to the animated frame (`overflow: hidden` /
   `clipToBounds()` / `.clipped()`):
   - *Mount (`animate_on_mount`).* `BOUNDS_WIDTH` / `BOUNDS_HEIGHT` start at
     `enter_from` (default `0`) and animate to the node's laid-out width /
     height; `BOUNDS_X` / `BOUNDS_Y` start at `enter_from` (default `0`) and
     animate via FLIP translation from `enter_from - laid_out_pos` to `0`.
   - *Change (`transition_on_change`).* When a state update or relayout changes
     the node's laid-out `(x, y, width, height)`, `BOUNDS_WIDTH` /
     `BOUNDS_HEIGHT` animate from the current presented width / height to the
     new laid-out width / height, and `BOUNDS_X` / `BOUNDS_Y` animate a FLIP
     translation from `presented_pos - new_laid_out_pos` to `0`.
   - *Unmount (`animate_on_unmount`).* While the exiting node is retained
     (§17.4), `BOUNDS_WIDTH` / `BOUNDS_HEIGHT` animate from the current
     presented width / height to `exit_to` (default `0`), and `BOUNDS_X` /
     `BOUNDS_Y` animate from the current presented position to `exit_to`
     (default `0`).

   The frame is the node's border box: its margins stay outside the animated
   frame. A track's change start is the *presented* value, so a layout change
   mid-flight re-targets from wherever the frame is.

   `AnimationTrack.bounds_origin` picks the space `BOUNDS_X` / `BOUNDS_Y`
   measure the position in (other properties ignore it):
   - `BOUNDS_ORIGIN_PARENT` (default): the parent's content box, as above. The
     track animates only the node's own move within its parent.
   - `BOUNDS_ORIGIN_ROOT`: the *bounds root*, the scrolled content of the nearest
     enclosing scroll view, lazy or not, else the viewport root. Positions
     ignore scroll offsets, so scrolling is never a move, while an item's
     move within a lazy list (a reorder, an item above it appearing or
     resizing) is one. Positions exclude ancestors' bounds FLIP offsets. Any
     change of that
     position, including from an ancestor's move, starts the change
     transition, and `enter_from` / `exit_to` are root positions. The node's
     presented root position follows its own track even while ancestors
     animate: its own offset is its track value minus its root position minus
     its ancestors' current FLIP offsets. A client that cannot sample those
     offsets per frame (web CSS transitions) subtracts the FLIP start offsets
     its ancestors began in the same update, so their motion carries it.

   On the web, the server-rendered page holds a `BOUNDS_WIDTH` /
   `BOUNDS_HEIGHT` mount at `enter_from` (a short CSS animation, only with
   scripting and without reduced motion) from first paint until the runtime
   takes the transition over, so the node never shows its final size first.

## 18. Conditional

`COMMAND_TYPE_CONDITIONAL` (`ConditionalParams {condition, then_commands,
else_commands}`) runs exactly one of its two command lists.

- **Order.** The dispatch depth cap is checked first, then the command's own
  `once` / `once_key` (claimed like `Action.once`, §12), then the condition. A
  conditional refused by the depth cap or an already-claimed `once` runs
  neither list.
- **Evaluation.** `condition` is evaluated exactly once, at dispatch, with the
  action's row scope and `$event` bound. Commands in the chosen list that run
  later (e.g. after a write in the same list) do not re-evaluate it.
- **Truthiness.** The then list runs iff the value is boolean `true` (or the
  string `"true"`, which is how mobile engines render it). Anything else,
  including `false`, `null`, a missing condition, and an evaluation error, runs
  the else list. Errors fail closed: they never select `then_commands`.
- **Limits.** The chosen list runs as a nested chain at `depth + 1`, so it
  counts toward the recursion depth cap, and an untrusted route runs at most
  the untrusted batch cap of its commands (the same cap as
  `COMMAND_TYPE_BATCH`).
- **Dispatch depth.** An action's own commands run at depth 0; every nested
  list (a `BATCH`, a `PARALLEL`, a branch, a `LET` / `FOR_EACH` body, a
  `DELAYED` or timer child, a continuation) runs one deeper. An untrusted
  route refuses a command at depth 3 or more
  (`SECURITY_MAX_RECURSION_DEPTH_UNTRUSTED`); a trusted route refuses one
  deeper than 16. A refused command runs nothing, and neither do its nested
  lists. An untrusted route runs at most 8 commands of any one list
  (`SECURITY_MAX_ACTION_BATCH_UNTRUSTED`), a trusted one 64.
- **Writes.** The chosen list's state writes apply in program order, like a
  batch.
- **Web.** The server-rendered handler lowers a conditional to an IIFE that
  evaluates the condition in `try`/`catch` (an error selects `else`). The
  runtime refuses a conditional whose condition is still a raw expression AST
  (one the compiler did not lower to CEL text): neither list runs.
- **Unknown clients.** A client that does not know this command type runs
  neither list.

### 18.1 Bindings: `LET` and `FOR_EACH`

`COMMAND_TYPE_LET` (`LetParams {bindings, commands}`) and
`COMMAND_TYPE_FOR_EACH` (`ForEachParams {list_expr, item_binding,
index_binding, commands}`) run their nested commands with names bound, the way
a repeater row binds its item. The compiler names every binding
`_ae_local_<name>`.

- **Scope.** A binding is added to the dispatching action's row scope (§8), so
  every expression of the nested commands reads it by name, ahead of a state
  key with the same name. It is visible to the nested commands only, including
  the continuations of a nested request (`on_success`, `on_error`), which run
  later with the same scope. Bindings are immutable.
- **`LET`.** Each `value_expr` is evaluated once, in order, at dispatch; a
  binding sees the ones before it. A value that fails to evaluate binds
  `null`. The compiler uses `LET` to carry a handler's locals across an
  `await`: the waited command is wrapped in a `LET` of the locals its
  continuation reads, instead of spilling them to state keys.
- **`FOR_EACH`.** `list_expr` is evaluated once, at dispatch. Anything other
  than a list runs nothing. The nested commands run once per element, in
  order, with `item_binding` bound to the element and, when `index_binding` is
  non-empty, `index_binding` bound to its zero-based index. At most 256
  elements run; the rest are skipped. The whole loop is one state batch, so
  observers see a single update. The compiler only emits `FOR_EACH` for a loop
  body with no asynchronous command (request, dialog, device capability,
  timer), no `break`/`continue`, and no assignment to the item or index;
  any other loop keeps the script tier.
- **Limits.** The nested commands run at `depth + 1`, so they count toward the
  recursion depth cap.
- **Web.** The server-rendered handler lowers both to an IIFE that declares
  each binding as a JavaScript local (a throwing value binds `null`); the
  nested commands lower all-or-nothing.
- **Server-sent.** A server-sent `LET` or `FOR_EACH` is dropped on every
  client (§8, "Server-sent commands take fixed values only").
- **Unknown clients.** A client that does not know these command types runs
  nothing.

## 19. Camera continuations

`CameraParams.on_success` / `on_error` / `error_state_key` continue a
`COMMAND_TYPE_CAMERA` once the camera answers.

- **One outcome.** Exactly one of the two lists runs per command, once, even if
  a host adapter reports twice. It runs as a nested chain at `depth + 1`.
- **Success.** The result is written to `target_state_key` and
  `target_binding` (as before), then `on_success` runs. `REQUEST_PERMISSION`
  succeeds with `"granted"` on Android and iOS.
- **Error.** The error message is written to `error_state_key` (when set), then
  `on_error` runs. Messages:
  - `"Cancelled"`: the user dismissed the camera or picker. Every platform uses
    this exact string, so a handler can tell a dismissal from a failure.
  - `"PermissionDenied"`: `REQUEST_PERMISSION` was denied.
  - `"CameraUnavailable"`: no camera adapter or plugin is installed.
  - Anything else: a platform failure (no camera, a decode error), passed
    through as the platform reports it.
- **Trust.** The camera is blocked on untrusted routes; a blocked command runs
  **neither** list and writes nothing, so it does not reveal whether a camera
  exists.
- **Web.** A camera command without continuations and without
  `error_state_key` keeps its old behavior: a failure propagates to the action
  and nothing is written.
- **Older clients** ignore the three fields: the result is still written, and
  neither list runs.

## 20. Server-action responses

What a 2xx server action applies, and the value it binds to `target_state_key`
/ `target_binding` (and that `await` resolves to in a script). One rule covers
both transports, so a typed `SERVER_ACTION` and a script `serverAction()`
leave the same state on every client.

| Body | Server patch applied | Value bound to the target |
|---|---|---|
| gRPC `ActionResponse` | `state_delta`, `entities` | `result` (nothing when unset) |
| JSON envelope: an object whose `state_delta` / `stateDelta` is an object or array | the envelope's delta (§2) | `result` when present, else the whole body |
| Any other JSON (plain object, array, scalar) | the body merged as state, **only when the action has no target** | the whole body |

- **The patch applies first**, then the target is written, so a target the
  patch also writes holds the bound value.
- **A target never swallows the patch.** Before this rule a JSON envelope with
  a target was only stored at the target on web (typed actions) and native, and
  only patched on web (script actions).
- **`result` is not state.** Without a target an envelope's `result` is
  dropped; a plain body is merged key by key, `result` included.
- **Trust.** The patch passes the server-response gate (§5); the target write
  passes the server-action gate.
- **Implementations.** Web: `applyServerActionBody` in `plugins/rpc.ts`, which
  the SSR-emitted `SERVER_ACTION` handler calls too. Android and iOS:
  `StateStore.apply_server_action_response` in the core
  (`json_response_envelope_value`). gRPC: `apply_action_response` and the web
  `grpc` plugin.

## 21. Dynamic command parameters (`*_expr`)

Where a command parameter carries both a static field `foo` and a CEL twin
`foo_expr`, `foo_expr` wins when set and is evaluated at dispatch time against
the live `StateStore` with the action's `row_scope` and `$event` in scope:

- **`SetStateParams.key_expr`.** Evaluated to a string key. Only keys starting
  with `"storage."` or `"session."` (`localStorage` / `sessionStorage`) are
  accepted; any other dynamic key is dropped. Passes the layout-command trust
  gate (§5), so untrusted routes redirect into `sandbox.*`.
- **`DelayedCommandParams.delay_ms_expr`.** Evaluated to a finite number (ms),
  defaulting to `0` on non-finite results, then clamped by the route's trust
  bounds (`clampDelayMs`).
- **`FetchResourceParams.url_expr` & `InvalidateResourcesParams.tag_pattern_expr`.**
  Evaluated to a string URL or tag pattern before untrusted-route allowlist and
  tag-ownership checks run.
- **Target node IDs (`FocusNodeParams.target_node_id_expr`,
  `BlurNodeParams.target_node_id_expr`,
  `ScrollIntoViewParams.target_node_id_expr`,
  `ScrollNodeParams.target_node_id_expr`,
  `ToggleClassParams.target_node_id_expr`).** Evaluated to a string node ID with
  any leading `#` stripped.
- **`ScrollNodeParams.{x_expr, y_expr}`.** Evaluated to finite numbers; when
  `relative` is true they supply `delta_x` / `delta_y`, otherwise `x` / `y`.
- **`DialogParams.{message_expr, title_expr}`,
  `ToggleClassParams.class_name_expr`, `SetMetadataParams.title_expr`,
  `ClipboardParams.text_expr`,
  `ShareParams.{title_expr, text_expr, url_expr, dialog_title_expr}`, and
  `ShareFile.{filename_expr, mime_type_expr, data_expr, url_expr}`.**
  Evaluated to strings at dispatch. `ShareParams.files` materializes raw bytes,
  base64/`data:` payloads, or fetched URLs (subject to route trust,
  `allowedRpc` / `connectDomains`, HTTPS, size, and basename-sanitization
  guardrails; `file://` and `content://` URLs are rejected) for the system
  share sheet on Web, Android, iOS, and Flutter.

## 22. Authentication

Which requests carry the user's credentials, how `sys.auth.*` is exposed, and
what changes when the active account changes. The app's `CredentialProvider`
supplies the tokens; the rules below decide *whether* a request gets them,
*which kind*, and how state and caches react. Tokens never enter state, CEL,
scripts, logs or `$event`.

**Configuration.** The top-level `auth` key of `aether_app_config.json`
(`"auth": "bearer"`, or `{ "mode": "bearer", "origins": [...] }`) sets the app
default mode (`none` | `cookie` | `bearer` | `session`; `true` means
`session`). The bundler stamps it into `AppPolicy.auth`, and `auth_origins` gets
`auth.origins` plus every `endpoints` route `origin` whose resolved `auth` is
enabled. Clients read both only from the bundle they ship. A developer host
(`app_kind: dev_host`) can't enable `auth`, and its clients never attach
credentials.

**Server actions** carry their own `ServerActionParams.auth`, which the
compilers resolve from `endpoints`: the matching route's `auth`, else
`endpoints.default.auth`, else the top-level mode.

**Read-only state (`sys.auth.*`).** Only display metadata enters the state
store, published exclusively by the client's `CredentialProvider` (or the SSR
`Authenticator` at first paint):

- `sys.auth.status`: `"signed_in"` | `"signed_out"` | `"unknown"`.
- `sys.auth.account`: `{id, displayName, email, avatarUrl}` when signed in,
  `null` otherwise.
- `sys.auth.accounts`: list of `{id, displayName, email, avatarUrl}` records.

Direct writes to `sys.auth` or `sys.auth.*` through `set_state`, `StateDelta`,
or script proxies are rejected across all sources and route-trust levels.

**Rule 1: attachment.** A request carries credentials of mode *m* only when:

1. it is an Aether request: a server action, route, layout, lazy view or
   `FETCH_RESOURCE`. Images and other media, and `http.fetch` from scripts,
   never carry them;
2. *m* is enabled: `ServerActionParams.auth` for server actions, the app
   default for everything else;
3. the route that issued it is trusted (§5). Route, layout and lazy-view
   requests fetch the app's own screens, not data a route chose, and count as
   trusted; rule 4 still keeps them to the allowed origins. A route prefetch
   does not: the route showing the link chose to send it, apart from any
   navigation, so a client attaches credentials only when that route is
   trusted;
4. its resolved URL is on the app's own origin or on an `auth_origins` entry,
   compared as scheme + host + port (default ports explicit). A bare path is
   the app's own server; a request in a foreign origin's session must be
   resolved against that origin first.

**Rule 2: kinds.** `bearer` sends `Authorization: Bearer <token>`, from
`credentialFor`; `cookie` uses the platform cookie jar (`credentials` on web,
native `CookieManager` / `HTTPCookieStorage` scoped to `auth_origins`);
`session` sends the header map the provider returns.

**Rule 3: 401 handling.** When an auth-enabled request that carried credentials
is answered 401 (gRPC: `UNAUTHENTICATED`), the client asks the provider to
refresh them once and retries once. Concurrent rejections of the same
credential share one single-flight refresh. A request that carried no
credentials is never retried. If the refresh returns no fresh credentials or
the retry also answers 401:

- `sys.auth.status` is set to `"signed_out"` and `sys.auth.account` to `null`;
- a server action runs its `on_error` commands with `error_state_key` set to
  `"unauthenticated"`;
- a route request renders the first of these that resolves to a screen, with
  status 401 at the requested URL: `errors.401`, the login route
  (`auth.login_route`; by convention `/login`, from `src/login.tsx` or
  `src/login.kt`), then `errors.default`. The login route and the `errors.*`
  screens never require authentication.

**Rule 4: account change (sign-in, sign-out, switch).** The client keeps the
*last known account*: the account the latest `signed_in` or `signed_out`
snapshot named (none after `signed_out`, and none after a rule 3 sign-out).
`unknown` means "not resolved yet", not "signed out": an `unknown` snapshot
publishes `status = "unknown"` and `account = null` and changes nothing else.
Whenever a `signed_in` or `signed_out` snapshot names a different account than
the last known one (none → `signed_in(a)`, `a` → `signed_out`, or `a` →
`signed_in(b)` with `a != b`), the client atomically:

1. clears `session.*` (and `sandbox.session.*`), the normalized entity store,
   `resource.*` and declared resource data keys, optimistic rollback stacks,
   and the route data cache (`page_cache`, pre-derived route layouts, and client
   route/resource caches);
2. **keeps** compiled layouts, style tables, and design tokens, which are
   user-independent;
3. re-keys `storage.*` to the active account (`StorageProvider` namespace
   `account:<id>` when signed in, `"default"` when signed out), preserving each
   account's persisted `storage.*` entries across switches;
4. re-requests the active route;
5. publishes the updated `sys.auth.*` snapshot in the same batch so bound
   expressions update automatically.

A snapshot update that keeps the same signed-in `account.id` (e.g., refreshed
`displayName`, `avatarUrl`, or `accounts` list), including one that follows an
`unknown` snapshot, updates `sys.auth.*` without clearing session, entities,
resources, or route caches. Layouts should treat `unknown` as loading: render
a placeholder, and neither redirect to sign-in nor show "Sign in" until the
status is `signed_out`.

**Rule 5: trust and activation.** `COMMAND_TYPE_AUTH` runs only on trusted
routes (ignored on untrusted routes). `AUTH_OP_SIGN_IN` and
`AUTH_OP_SWITCH_ACCOUNT` require user activation; without it, `on_error` runs
with `$event.error = "user_activation_required"`.

**Rule 6: no provider registered.** When no `CredentialProvider` is registered:

- `COMMAND_TYPE_AUTH` runs `on_error` with `$event.error = "unavailable"`;
- requests go out without credentials;
- `sys.auth.status` remains `"unknown"`, which is not signed out (rule 4); a
  401 does not change it.

- **Providers.** Android `Auth.provider` (`CredentialProvider`), iOS
  `Auth.shared.provider`, Flutter `AetherAuthManager.shared.provider`
  (`AetherAuthProvider`), Web `Aether.registerCredentialProvider(...)`.
  The host sets the policy from the bundle it ships (`AuthPolicy.fromBundle` /
  `aetheruxClientAuthPolicy`). Credentials are cached per origin and kind until
  they expire or the provider changes.

- **Server.** `server.auth` in `aether_app_config.json` configures how the
  server checks a request's credentials (`session_endpoint`, `trusted_header`,
  or the development-only `static` verifier) and which routes need a
  signed-in principal (`public_routes`, `protected_routes`, `require`). An
  unavailable verifier answers 503 on routes that need a principal and renders
  other routes signed out; an invalid configuration stops the server at
  startup.

- **Vectors.** `conformance/testdata/auth_attachment_corpus.json`, run by
  `aether_common::auth` (shared by Android and iOS through
  `aetherux_client_auth_attachment`), Flutter
  `phase6_auth_offline_telemetry_test.dart`, and
  the web runtime's port; and
  `conformance/testdata/auth_account_reset_corpus.json`, run by
  `aether_core::auth_state`, Flutter `phase6_auth_offline_telemetry_test.dart`,
  and the web runtime's `auth_spec.ts`.

## 23. Media sessions

Which media node owns the app's one media session: the lock-screen and
notification metadata, the remote, headset and lock-screen controls,
background playback, and picture-in-picture (PiP). The rules decide
*ownership*; each platform presents it (Android `MediaSession` and a
`mediaPlayback` foreground service, iOS `MPNowPlayingInfoCenter` /
`MPRemoteCommandCenter` / `AVAudioSession`, web `navigator.mediaSession`).

**Fields.** On a VIDEO or AUDIO node:

- `media_session` (`MediaSessionMetadata {title, artist, album, artwork_url,
  duration_seconds}`): the now-playing metadata. Each string may be bound
  (binding keys `mediaSession.title`, `mediaSession.artist`,
  `mediaSession.album`, `mediaSession.artwork`); `artwork_url` follows the
  `safe_image_url` policy; `duration_seconds` 0 means use the player's own.
- `media_background` (`MEDIA_BACKGROUND_POLICY_AUDIO`): keep playing audio in
  the background.
- `media_pip` (`MANUAL` | `AUTO`): picture-in-picture, VIDEO only.
- `media_remote_playback`: allow remote playback routes.

**Configuration.** The top-level `media` key of `aether_app_config.json`
(`{"background_audio": true, "pip": true, "remote_playback": ["airplay",
"web", "cast"], "cast_receiver_app_id": "..."}`) compiles into
`AppPolicy.media`. Every default is off, and a developer host (`app_kind:
dev_host`) can enable none of it. Clients read it only from the bundle they
ship (the SSR clamps web pages from the server's config).

**Clamp.** Before a node takes part, every client clamps its fields
(`aether_common::media::clamp_capabilities`): on an untrusted route (§5) the
node may play but gets no session, no background audio, no PiP and no remote
playback (a debug log names the ignored field); on a trusted route it gets
`media_session` as written, `media_background` only with
`media.background_audio`, `media_pip` only with `media.pip`, and
`media_remote_playback` only when `media.remote_playback` lists a route.
Background audio also needs `media_session`.

**Rule 1: one owner.** The owner is the node that most recently *started
audible playback* (`onPlay`, or unmuting while playing) with a clamped
`media_session`. When another such node starts, ownership moves and the
previous owner pauses (and leaves PiP). Muted playback (inline autoplay) and
nodes without `media_session` never take the session and never pause the
owner. Pausing or ending keeps ownership, so the lock screen can resume it.

**Rule 2: background.** When the app goes to the background, every playing
node pauses except the owner when it has background audio, and except the
owner that enters PiP (rule 3). Playback that starts while the app is in the
background (a lock-screen play) survives only under the same conditions.

**Rule 3: PiP.** `MEDIA_COMMAND_ENTER_PIP` / `EXIT_PIP` act on a node with a
clamped `media_pip`; anything else is ignored. With `AUTO`, the playing owner
VIDEO enters PiP when the user leaves the app. In PiP the client renders only
that node's surface, and leaving PiP restores the screen. `onPipChange`
(`$event.pip`) fires on every transition and `media.<id>.pip` mirrors it.
Closing the PiP window while the app is in the background pauses the node
unless it may continue as background audio.

**Rule 4: remote controls** (play, pause, seek, next, previous) act on the
owner only; with no owner they are ignored. Play, pause and seek go to the
owner's controller and raise its usual `onPlay` / `onPause` /
`onTimeUpdate`; next and previous raise `onNextTrack` / `onPreviousTrack`.

**Rule 5: unmount.** Unmounting the owner (or removing its `media_session`)
ends the session and closes its PiP window, unless a `shared_element_tag`
transition moves the same media to another node that has `media_session`
(the miniplayer), which inherits the session and its playback.

**Rule 6: remote playback.** `MEDIA_COMMAND_REQUEST_REMOTE_PLAYBACK` opens the
platform route picker for a node with a clamped `media_remote_playback`
(AirPlay on iOS and Safari, the Remote Playback API in browsers, Cast where
the app links the Cast module); otherwise it is ignored.
`onRemotePlaybackChange` (`$event.remote`, `$event.deviceName`) fires on
connect and disconnect and `media.<id>.remote` mirrors it.

**State keys** (written by the client, read-only to layouts like every
`media.<id>.*` key): `media.<id>.session` (this node owns the session),
`media.<id>.pip`, `media.<id>.remote`.

- **Vectors.** `conformance/testdata/media_session_corpus.json`, run by
  `aether_core::media_session`, the web runtime's `media_session_spec.ts`,
  Android's and iOS's `MediaSessionArbiterTest`, and Flutter's
  `phase5_forms_media_html_test.dart`.

## 24. Device commands: haptics and locale

**`COMMAND_TYPE_HAPTIC`.** Every client writes the pattern it played to
`sys.haptic.last_type` before playing it, whether or not the device can
vibrate, so a layout (and the conformance corpus) can observe the command:
`selection`, `light`, `medium`, `heavy` (`HAPTIC_PATTERN_IMPACT_*`),
`success`, `warning`, `error` (`HAPTIC_PATTERN_NOTIFICATION_*`), or `custom`.
The key is renderer bookkeeping: layouts read it and never write it (§5).

**`COMMAND_TYPE_SET_LOCALE`.** A valid BCP 47 tag (or `locale_expr` value) is
saved as the app's locale and published right away to `sys.locale` (the
canonical tag) and `sys.dir` (`rtl` or `ltr`), before the route reloads in the
new language; an empty `locale` resets to the device locale and publishes
that. A tag that is not BCP 47, and a `locale_expr` that evaluates to nothing
(empty or `null`), are ignored: nothing is saved or published. On the web the
server-rendered reload publishes them.

**Conformance.** `conformance/testdata/client_behavior_corpus.json` (built by
`behavior_conformance_test.rs` and `behavior_corpus_cases.rs`) runs every
`CommandType` on Android, iOS, and the web SSR, including the dispatch
limits of §18, the request outcomes of §6 and §20, and the gestures these
commands require.

## 25. Notifications

Push notifications (`COMMAND_TYPE_NOTIFICATIONS`, `sys.notifications.*`, and
`aether_app_config.json` `notifications`) govern permission requests, push
token registration, tap routing, foreground delivery, and account changes on
Android, iOS, and Web.

**Configuration.** Enabling `notifications` (`"notifications": true` or an
object) compiles into `AppPolicy.notifications` (`NotificationsPolicy`). Every
default is off, and a developer host (`app_kind: dev_host`) cannot enable it.
When `register_endpoint` or `unregister_endpoint` is omitted, they default by
convention to `"/_aether/api/v1/push/register"` and
`"/_aether/api/v1/push/unregister"`. Unversioned `/_aether/` push endpoints
outside `/_aether/api/v1/` are rejected. When `auth` (§22) is enabled, any
external `https://` origin on a push endpoint is included in
`AuthPolicy.origins`.

**Read-only state.** Only the platform notifications adapter may write
`sys.notifications` and `sys.notifications.*`; `set_state`, `StateDelta`, and
script writes are rejected:

- `sys.notifications.permission`: `"default"` | `"granted"` | `"denied"` |
  `"provisional"` (seeded to `"default"`).
- `sys.notifications.registered`: boolean (seeded to `false`).

**Rule 1: `REQUEST_PERMISSION`.** Requires a trusted route (§5) and transient
user activation (consuming the gesture on Android and iOS; refused on
untrusted routes without running `on_success` or `on_error`; fails with
`$event.error = "user_activation_required"` without a gesture). Resolves to
the platform authorization status, updates `sys.notifications.permission`, and
runs `on_success` when `"granted"` or `"provisional"`, else `on_error`
(`"denied"`, `"unavailable"`, or `"failed"`).

**Rule 2: `REGISTER` and `UNREGISTER`.** Refused on untrusted routes.
`REGISTER` requires `sys.notifications.permission` to be `"granted"` or
`"provisional"` (else `on_error` `"denied"`), obtains an opaque
`PushToken {platform, token, transport}` from the platform `PushTransport`,
and sends `POST <register_endpoint>` with `{token, platform, transport,
appVersion, locale}` authenticated under §22 (`AuthRequestKind::Notifications`,
inheriting `auth.mode`). When `auth` is enabled and no account is signed in,
registration fails (`"unauthenticated"`). On 2xx, `sys.notifications.registered`
becomes `true` and `on_success` runs. `UNREGISTER` posts the same payload to
`<unregister_endpoint>` and sets `sys.notifications.registered` to `false`.
When the OS rotates a push token while registered, the client re-registers
automatically.

**Rule 3: tap routing.** A push payload carries an `aether` object:
`{"aether": {"route": "/watch", "params": {"v": "abc123"}, "channel":
"uploads", "id": "n_123"}}` (or stringified JSON under `data.aether` on FCM).
The target `route` is canonicalized (`route_trust_key`) and checked against
the app's own route table (`AppPolicy.notifications.app_routes`); any empty,
external, protocol-relative, fragment-bearing, traversal, or unconfigured
route is ignored (`"ignored_route"`). Duplicate taps on a non-empty `id`
within the bounded history window are ignored (`"ignored_duplicate"`). On a
cold start the validated target becomes the initial route instead of
`default_route` (`"cold_start"`); when warm it runs `NAVIGATE` on the active
stack (`"warm_navigate"`).

**Rule 4: foreground arrival.** When `notifications.foreground` is `"action"`,
arriving foreground pushes suppress the OS banner and fire the active root
screen's `onNotification` action with `$event = {id, route, params, title,
body}` (with `route` cleared to `""` and `params` to `{}` if outside the app's
route table). When `"banner"` (the default), the OS displays the notification
banner normally.

**Rule 5: account change.** On a principal transition (§22 rule 4: `A -> B` or
`A -> signed_out`), if a push token is registered under `A`, the client sends
`POST <unregister_endpoint>` under `A`'s credentials before clearing state,
resets `sys.notifications.registered` to `false`, and when transitioning to a
signed-in principal `B` with permission `"granted"` or `"provisional"`,
automatically registers for `B`.

- **Vectors.** `conformance/testdata/notifications_tap_routing_corpus.json`,
  run by `aether_core::notifications_state`, Android `NotificationsTest`, iOS
  `NotificationsTest`, Flutter `phase6_auth_offline_telemetry_test.dart`, and
  Web `notifications_spec.ts`.

## 26. MCP App embeds

`UIScreen.mcp_app_embeds` (`<McpApp>`) are embedded MCP Apps (SEP-1865 `ui://`
resources). Each embed is rendered by the nodes that carry a matching
`UINode.mcp_app_slot`. The core copies the table out before it publishes the
render tree, and keeps it with a cached template archetype
(`core/src/mcp_apps.rs`).

**Rule 1: reserved slot state.** The prefix `mcp_apps.` is owned by the
client. Layouts read it, and compilers reject author writes to it. For each
embed `<id>`:

| Key | Values |
| --- | --- |
| `mcp_apps.<id>.status` | `"loading"`, then `"ready"` or `"error"` |
| `mcp_apps.<id>.format` | `"html"` or `"aether"`: the format the embed renders as. It starts as `"aether"` for an embed whose `accepted_formats` include `AETHER_PB` (on native clients) and `"html"` otherwise; an `auto` embed whose resolver answers HTML switches it to `"html"`. On the web it is `"html"` from the first paint, because the web renders every format as HTML. |
| `mcp_apps.<id>.error` | the failure message, or `null` |
| `mcp_apps.<id>.kind` | `resolve`, `format`, `policy`, `handshake`, `crashed`, `render`, or `null` |

The web SSR seeds `status = "loading"` and `format = "html"` into the page
state; native clients seed the same keys with the initial format above. A
client writes the keys whenever an embed starts resolving, finishes, or fails.

**Rule 2: resolution.** A client resolves an embed while one of its slot nodes
is mounted: an `HTML` node with role `SOLE` / `HTML_CONTENT` (a web view), or on
native clients a `LAZY_VIEW` with role `SOLE` / `AETHER_CONTENT` (a native
`.pb` guest; a `LAZY_VIEW` with role `HTML_CONTENT`, or without a valid embed
id, renders nothing). It resolves again only when the evaluated
`resource_uri_expr` changes or an error boundary resets, and it drops the
answer to a resolution that was superseded. The resolver is the app's
`mcp.readResource` host function when one is registered (with
`accept = ["aether", "html"]` or the subset the embed accepts), and its answers
are never trusted. Otherwise it is the Aether server's
`GET /_aether/api/v1/mcp_apps/resolve?…&accept=aether,html` (or `aether` /
`html`). A client accepts only the formats the embed accepts, and only `url`s
that resolve to http(s). The frame never gets `allow-same-origin` (or its
native equivalent). Permissions are granted only when the server's answer is
`trusted`. When an `auto` native slot's resolver answers HTML, the client hands
the checked answer to the embed's `HTML_CONTENT` slot, which mounts without a
second request.

**Rule 2a: native `.pb` guests.** A `format: "aether"` answer (an inline
base64 `blob`, at most 4 MiB, or an http(s) `url` fetched without cookies,
credentials, or redirects) mounts in an isolated guest viewport:

- Its own state store (never persisted), Boa realm (`mcp_app:<id>:<seq>`), and
  dispatcher. The host pushes `mcp.input` (`input_expr`), `mcp.result`
  (`result_expr`), `mcp.hostContext`, and `mcp.active` into it and re-pushes
  them when they change; the guest cannot write them.
- `Aether.mcpApp.callTool` / `sendMessage` / `updateModelContext` / `openLink`
  / `requestDisplayMode` queue SEP-1865 requests that the host handles exactly
  as a web view's (rule 4) and whose replies settle the guest's Promises.
  `Aether.host('callTool', {name, arguments})` is `tools/call`; every other host
  function is refused. External http(s) navigation becomes `ui/open-link`; the
  guest never navigates the host, changes its title or locale, or uses its
  router.
- Even when `trusted`, the guest may not use the camera, location, biometrics,
  file picker, auth, or notifications, may not read the clipboard, and writes
  the clipboard or shares only right after a user gesture.
- Every outbound request (server actions, resources, images) must match the
  answer's sanitized `_meta.ui.csp.connectDomains` (CSP3 host-sources;
  default-deny when empty) unless the answer is `trusted`, and is sent without
  the host's cookies, auth manager, offline queue, or response cache.
- Its `agent_tools` never reach the host's agent surface.
- `_meta.ui.prefersBorder` draws a 1 dp host border unless the slot declares
  its own. `ui/notifications/size-changed` sets the slot height.
- On unmount, URI change, or failure the client runs the guest's
  `Aether.mcpApp.onTeardown` callbacks (`mcp.active` becomes `false`), forwards
  their final notifications to the host, and disposes the guest. A screen that
  does not parse fails with `render`.

**Rule 3: lifecycle actions.** When a resolution finishes, the client runs the
embed's `onLoad` action with `$event = {format}` (`"html"` or `"aether"`).
When the embed fails, the
client runs `onError` with `$event = {error, kind}` and then hands the failure
to the nearest `ERROR_BOUNDARY`. An app that loads but sends no `ui/initialize`
within 10 s fails with `handshake`. A web view whose process dies fails with
`crashed`. A request handler that fails is answered with a JSON-RPC error and
is not an embed failure.

**Rule 4: the SEP-1865 bridge.** The client is the MCP Apps host.
`ui/initialize` is answered with `protocolVersion "2026-01-26"`. The app is
ready only after `ui/notifications/initialized`. From then on:

- `ui/notifications/tool-input {arguments}` (from `input_expr`) and
  `ui/notifications/tool-result` (from `result_expr`, shaped as a
  `CallToolResult`) are sent once, and again whenever the value changes (deep
  equality).
- `host-context-changed` is sent when the theme changes.

`tools/call`, `ui/message`, `ui/update-model-context` and `ui/open-link` run
`onToolCall`, `onMessage`, `onContextUpdate` and `onOpenLink`. `$event` is the
request's `params`, and the same shapes apply to Aether `.pb` embeds.
`tools/call` is answered with `tool_call_result_expr` evaluated with the same
`$event` (or `{}`). The other requests are answered with `{}`.

| Request or notification | Handling |
| --- | --- |
| `ui/open-link` | Accepts only http(s). Without `onOpenLink`, the client opens the URL itself. |
| `ui/request-display-mode` | Answered `{mode: "inline"}`. |
| `ui/notifications/size-changed` | Sets the frame height (capped at 20000). |
| Requests before `ui/initialize` | Rejected with `-32600`. |
| Unknown methods | Rejected with `-32601`. |
| Messages from any other window or frame | Ignored, and never reach a node's `message` action. |

`ui/resource-teardown` is sent to a ready app before its document is
replaced.

- **Vectors.** `aether_core::mcp_apps` and
  `c_node_tree_tests::mcp_apps_c_abi_vectors_match_mcp_apps_tests` tests (core
  & C ABI bridge), web `mcp_app_host_spec.ts`, SSR `html/tests/mcp_apps.rs`,
  the Android and iOS MCP App host tests, and Flutter
  `mcp_app_host_test.dart` / `phase5_forms_media_html_test.dart`. Native `.pb`
  guests (rule 2a): `mcp_apps_tests.rs`, Android `McpAppHostTest.kt`, iOS
  `McpAppHostTest.swift`, and Flutter `mcp_app_host_test.dart` (`native .pb
  McpApp`).

## 27. Suspense pending state

A `SUSPENSE` shows its `FALLBACK` while it is *pending* and its other children
(its content) once it settles. The same layout behaves the same on every
client (`core/layout_solver/README.md` §7 rule 4d).

**Rule 1: pending.** A `SUSPENSE` is pending while either:

- its streamed content has not arrived (the web, whose SSR streams every
  `SUSPENSE`'s content as a deferred fragment, and native clients that read a
  streamed layout, rule 6), or
- a client-side *suspension source* under it has not settled since that
  source first mounted.

The suspension sources are a `LAZY_VIEW`'s first load and an `<McpApp>`
embed's first resolution (`mcp_apps.<id>.status` leaving `loading`). A source
settles when it loads, fails (the failure then goes to the nearest
`ERROR_BOUNDARY`, as before), or unmounts. A source suspends the nearest
`SUSPENSE` ancestor that has a `FALLBACK` child; a `SUSPENSE` without one is
skipped, and a source inside a `FALLBACK` never suspends that `FALLBACK`'s own
`SUSPENSE`.

**Rule 2: no flashing back.** Only a source's first load suspends. A
`LAZY_VIEW` whose `src` changes, or an embed whose `uri` changes, keeps its
previous content up while the next one loads, and its `SUSPENSE` stays
revealed.

**Rule 3: rendering.** A pending `SUSPENSE` lays out its `FALLBACK` (a block)
and gives its content no box. The content stays mounted, hidden (invisible,
out of the accessibility tree, not hit-testable), so its sources keep loading;
settling only reveals it, with its state intact.

**Rule 4: state (native clients).** The client-owned key
`sys.suspense_pending` lists the ids of the pending `SUSPENSE`s, separated by
whitespace; the core's layout reads it (`AdapterEnv.pending_suspense`) and the
hosts' renderers pick the children to show from it. It is derived from
`sys.suspense_sources`, whose whitespace-separated `<suspenseId>|<sourceId>`
tokens list the registered sources: a suspense is pending while at least one
token names it. Clients write both keys together; layouts never write them.
The web tracks the same registry on the DOM (`src/suspense.ts`): it mounts
streamed content that holds a source beside the `FALLBACK`, hidden and out of
flow, and reveals it in place (nothing moves, so frames do not reload) once
every source under it has settled.

**Rule 5: no first-frame flash (native clients).** A `SUSPENSE` whose content
holds a source is pending from its layout's first frame, not from the frame
after its sources mount. Right before each layout apply, under one lock, the
client writes `sys.suspense_loaders` (the whitespace-separated kinds of source
it loads: `lazy_view`, `mcp_app`) and `sys.suspense_seed_owner` (an id of the
viewport being applied). The core's layout apply then adds a
`<suspenseId>|seed:<owner>` token for every `SUSPENSE` (rule 1's nearest one,
with a `FALLBACK`) whose content holds a source of one of those kinds: a
`LAZY_VIEW` with a url, or an `<McpApp>`'s HTML slot. A source's first
registration with a suspense replaces that suspense's seed, whichever viewport
seeded it. Each viewport drops only its own unclaimed seeds (their source never
mounted: an inactive route, a hidden parent), once its root has rendered its
first frames, and their suspenses reveal: Android and iOS two display frames
after the viewport root renders (iOS: four frames after the apply for a
viewport no SwiftUI root renders), and Flutter two post-frame callbacks.
Tagging seeds by viewport
keeps a parent's settle from dropping the seeds of a nested lazy view's
sub-viewport, which shares the store. The web needs no seeds: its runtime
mounts streamed content that holds a source hidden from the start.

**Rule 6: streamed layouts (native clients).** A native client that sends
`Accept: application/x-aether-layout-stream` with a protobuf layout request
gets the route as one chunked response of frames when its layout holds a
streamable `SUSPENSE` (an id, a `FALLBACK`, and other children), the way the
web gets its page; otherwise the response is the layout, whole. Every frame is
a varint length and a serialized `LayoutResponse`, read with the core's
`layout_stream_frame_header`:

- **Frame 0, the shell:** the response with each streamable `SUSPENSE`'s
  content removed (its `FALLBACK` kept) and those ids in
  `streamed_suspense_ids`. It carries no `lfh` and the response no `ETag`, so
  a shell is never cached as the route's layout. The client applies it as any
  layout, and the apply adds a `<suspenseId>|stream:<owner>` token for each id
  (the owner of rule 5), after dropping the tokens of the viewport's previous
  layout: the shell's first frame shows those `FALLBACK`s.
- **One frame per streamed `SUSPENSE`, in tree order** (an outer suspense
  before the ones its content holds): `tree_patches` inserting its content at
  its original child indices, and its id in `settled_suspense_ids`. The client
  applies it as any tree patch to the viewport that applied the shell, and the
  apply replaces the stream token: with a seed of the same owner when the new
  content holds a source the client loads (rule 5; the client then drops it
  like any seed if no source claims it), otherwise with nothing, and the
  suspense reveals.

Clients ask for a stream on the layout fetches whose result they apply at
once: route loads and lazy views (Android `RouteResolver` and
`fetchLazyLayout`, iOS `LayoutStream.load`, and Flutter
`AetherClient.fetchRoute` and lazy views), never on a prefetch. The fetch reads
frame 0 and returns it as the layout; the rest of the response waits, keyed by
those bytes, until the client's single layout apply (Android
`applySerializedLayout`, iOS `applyAetherLayout`, and Flutter
`RuntimeController.loadLayoutBytes`)
applies them, and then follows into that viewport frame by frame, on its UI
thread, until it ends or the viewport shows another layout. An unclaimed rest
is dropped after 30 seconds.

A stream that stops early leaves its unsettled suspenses on their `FALLBACK`,
as a web page whose deferred fragment never arrives. The core assembles, from
the frames it applies, the whole layout a stream delivers; a shell applied
again without its stream (a back stack, a route cache) applies that layout
once the stream completed. Static `.pb` routes are never streamed.

- **Vectors.** `aether_core` `computed_tests.rs`, `layout_ffi_tests.rs`,
  `upb_parser_tests.rs` and `layout_stream_tests.rs` (rule 4d layout, the
  environment key, rule 5's seeds, and rule 6's framing and tokens), the
  server's `layout_stream_tests.rs` (rule 6's frames), the clients'
  `LayoutStreamTest` (Android, iOS) and `layout_stream_test.dart`
  (Flutter) (rule 6's readers), web `suspense_spec.ts`, Android
  `ComponentRegistryActionAndLazyViewTest`, iOS `LazyViewTest`, and Flutter
  `phase4_layout_scroll_gestures_test.dart` / `lazy_view_test.dart` /
  `mcp_app_host_test.dart`.

## 28. Lazy view loading

A `LAZY_VIEW` loads the layout at its `src` into its place. *When* its first
load starts is the same on every client.

**Rule 1: lazy by default.** A `LAZY_VIEW` whose `loading` is unset or `lazy`
(`UINode.loading_strategy` `LOADING_STRATEGY_UNSPECIFIED` / `_LAZY`) starts
its first load once its box comes within one viewport of the visible viewport:
the box intersects the viewport grown by its own width on the left and right
and its own height above and below. Edges touching count, so a zero-size box
on the margin is near. The box is measured where it is drawn, after scrolling
and unclipped by its scroll containers; the web's IntersectionObserver applies
the same margin to the scroll containers it sits in (`scrollMargin`).

The viewport is the area the screen renders into (the page's viewport on the
web, the canvas on native clients), and positions are measured from its
top-left, wherever it sits in the window. The check runs again whenever the
box moves (layout or scrolling) and whenever the viewport resizes, so a resize
alone can bring a waiting view near.

**Rule 2: eager.** `loading="eager"` (`LOADING_STRATEGY_EAGER`) starts the
first load at mount.

**Rule 3: under a pending `SUSPENSE`.** While a `SUSPENSE` hides the view's
box (§27 rule 3), the view is near when that `SUSPENSE`'s shown `FALLBACK` is:
the `FALLBACK` of the outermost pending `SUSPENSE` whose content holds the
view. The view registers its first load as a suspension source at mount, even
while it waits (§27 rule 1), so the `FALLBACK` stays up until the view has
loaded, however long it waits.

**Rule 4: after the first load starts.** A new `src` loads at once (§27 rule
2 keeps the previous content up meanwhile). A `src` cleared to nothing unloads
the view, which then waits again for its next `src` to come near.

- **Clients.** Web `lazy_views.ts` (`LAZY_LOAD_VIEWPORT_MARGIN`; the
  IntersectionObserver re-checks on resize), Android `LazyViewLoading.kt`
  (`nearViewportProbe`, re-checked on a window resize), iOS
  `LazyViewLoading.swift` (measured in the canvas's `LazyViewport`
  coordinate space), and Flutter `lazy_view_loading.dart`
  (`AetherLazyViewportScope`, rebuilt on resize).
- **Vectors.** Compiler `lazy_view_loading_lowers_to_its_loading_strategy`,
  SSR `test_eager_lazy_view_is_marked_for_the_runtime`, web
  `lazy_view_loading_spec.ts`, Android `ComponentRegistryActionAndLazyViewTest`,
  iOS `LazyViewTest`, and Flutter `lazy_view_test.dart`.

## 29. Agent tools

Screens declare agent-callable tools with `useTool(name, options)` (lowered to
`UIScreen.agent_tools`). Web exposes them through WebMCP
(`navigator.modelContext` and declarative `<form toolname=...>` stamps), Android
through AppFunctions (`AgentTools`), iOS and macOS through App Intents
(`Intents`), and Flutter through `AgentToolBridge`.

**Rule 1: wire-name aliasing (`AE1098`).** Every tool name, parameter name, and
nested `OBJECT` property name exceeding 30 ASCII characters receives a
deterministic 30-character `wireName` (`<prefix>_<hash4>`) on the wire. The
published catalog advertises `wireName` to external agents while preserving the
author `name`. Invocations accept either `wireName` or author `name` for the
tool, parameters, and nested `OBJECT` properties (with `wireName` taking
precedence), and incoming arguments are remapped to author `name` before handler
execution; undeclared keys are dropped.

**Rule 2: reactive availability guards.** A tool's `available` expression lowers
to `availability_guard` (CEL). Whenever screen state changes, each client
re-evaluates `availability_guard` against the shared `StateStore`: tools whose
guard evaluates to falsy (`false`, `null`, `0`, `""`) remain in the full
descriptor list with `available: false`, are omitted from `availableTools` (and
unregistered from `navigator.modelContext` on the web), and refuse invocation
with `"Tool <wireName> is not available."`.

**Rule 3: fail-closed validation before state writes.** Invoking an unknown tool
(`"Unknown tool: <name>"`), an unavailable tool, a non-object JSON payload
(`"The arguments must be a JSON object."`), or a payload missing any `required`
parameter (`"Missing required argument: <wireName>"`) fails immediately before
touching any form control or `StateStore` key.

**Rule 4: bound and unbound control filling.** Validated arguments write each
parameter's `bound_state_key` (or `implicit_state_key` for unbound form
controls) through the route's trust write gate
(`StateWriteSource::LayoutCommand`) and update any `bound_node_id` platform
control before running `on_execute`.

**Rule 5: form-linked fill-and-wait lifecycle.** A tool linked to `form` without
`autoSubmit: true` fills the form, focuses it, and suspends until the user
submits that exact `(viewport, formId)`:

- A newer invocation on the same form supersedes the waiting call with
  `"Superseded by a newer call."`.
- Submitting a different form (including a same-id `<form>` inside another
  `<LazyView>` sub-viewport) leaves the waiting call pending.
- When the user edits bound or unbound controls before submitting, the handler
  and result observe the user-submitted values coerced to each parameter's
  declared type (`integer`, `number`, `boolean`, `string_array`, `object`).
  Without an explicit `result` or `execute` return value, the tool resolves with
  `"The user submitted the form with <sorted-json>."`.
- Unloading or replacing the owning screen or `<LazyView>` sub-screen cancels
  pending waits with `"The screen changed..."`.

**Rule 6: untrusted consequential policy (`AE1099`).** On an untrusted route
(`is_trusted: false`), a tool with `consequential_hint: true` and no `form` is
refused before any state write (`"This tool needs a trusted screen."`). A
form-linked consequential tool omits `toolautosubmit` in SSR and forces
fill-and-wait at runtime even if `auto_submit: true` is present on the wire,
while isolating `storage.*` and `session.*` reads and writes to
`sandbox.storage.*` and `sandbox.session.*` without reading or overwriting host
storage.

**Rule 7: `<LazyView>` sub-screen merging and precedence.** Mounted `<LazyView>`
sub-screens contribute their `agent_tools` to the active root session in mount
order, sharing reactivity over the root `StateStore` even when the root screen
itself declares zero tools. On duplicate `wireName`, the root screen always wins
(even when its tool is currently guarded off with `available: false`), followed
by `<LazyView>` sub-screens in mount order; guarded-off winners are never
shadowed by later duplicates. Unmounting or reloading a `<LazyView>` removes or
refreshes its tools, cancels its pending form waits, and promotes the next
mounted sub-screen if one was shadowed.

**Rule 8: result formatting and budget.** `null` and `undefined` results format
as `""`, strings are returned verbatim, and other JSON values serialize as
compact JSON. Results exceeding `AGENT_TOOL_RESULT_MAX_CHARS` (1,500 Unicode
scalar code points) truncate to 1,499 Unicode scalar code points followed by
`'…'` (`U+2026`), never splitting a UTF-16 surrogate pair.

- **Clients.** Core `core/src/agent_tools.rs`, Web SSR
  `client/web/ssr/src/html/agent_tools.rs`, Web Runtime
  `client/web/runtime/src/plugins/webmcp.ts`, Android `AgentTools.kt`,
  iOS `Intents.swift`, and Flutter `agent_tool_bridge.dart`.
- **Vectors.** `conformance/testdata/agent_tools_corpus.json` (generated by
  `conformance/agent_tools_conformance_test.rs`), replayed by Core
  `agent_tools_tests.rs`, Web `webmcp_spec.ts`, Android `AgentToolsTest.kt`,
  iOS `AgentToolsTest.swift`, and Flutter `agent_tool_bridge_test.dart`.

## 30. Physics springs

A transition track (§17) can move on a damped spring instead of a duration and
a timing curve: `AnimationTrack.spring`, or the node's `AnimationConfig.spring`
for tracks that set no `duration_ms` or `curve` of their own. The IR carries
the author's intent (a preset), and each client resolves it with its own
platform's springs, so motion feels native everywhere. The reference is
`common/src/spring.rs`. `conformance/testdata/spring_vectors.json` (generated
from RK4 integration by `tools/testing/gen_spring_vectors.py`) is replayed by
the reference, the web runtime (`spring_spec.ts`), Android
(`AetherHostCommandTest.springsMatchTheSharedVectors`), iOS (`SpringTest`) and
Flutter (`m1_widget_and_layout_test.dart`).

1. **Resolution.** A `SpringSpec` is *active* when its `preset` is not
   `SPRING_PRESET_UNSPECIFIED` or it sets `stiffness` or `damping_ratio`
   (`mass` and `rest_threshold` alone are not a spring). An active spec starts
   from its preset's values in the client's *platform family* and overrides
   them with each explicit positive, finite field. `SPRING_PRESET_PLATFORM_DEFAULT`
   (and an explicit spec without a preset, or an unknown preset) on an
   `OPACITY`, `BACKGROUND_COLOR` or `TEXT_COLOR` track is `SPRING_PRESET_EFFECTS`: no
   platform overshoots non-spatial properties. Mass defaults to 1 and
   `rest_threshold` to 0.001.

   | Preset | Material family (ζ, k) | Apple family (ζ, k) |
   | :-- | :-- | :-- |
   | `PLATFORM_DEFAULT` | 0.9, 700 (M3 default spatial) | 1, (2π/0.5)² (`.smooth`) |
   | `SNAPPY` | 0.9, 1400 (M3 fast spatial) | 0.85, (2π/0.5)² (`.snappy`) |
   | `BOUNCY` | 0.6, 800 (M3 expressive fast spatial) | 0.7, (2π/0.5)² (`.bouncy`) |
   | `GENTLE` | 0.9, 300 (M3 slow spatial) | 1, (2π/0.8)² (`.smooth(duration: 0.8)`) |
   | `EFFECTS` | 1, 1600 (M3 default effects) | 1, (2π/0.5)² (`.smooth`) |

   Android uses the Material family and iOS the Apple family. The web follows
   its platform style (item 4). Flutter follows its target platform: Apple on
   iOS and macOS, Material elsewhere.
2. **Motion and settling.** The track moves from its start value `a` to its
   target `b` as `a + (b − a)·x(t)`, where `x` solves
   `m·x'' = −k·(x − 1) − 2ζ√(km)·x'` from `x(0) = 0`. The track *settles* at the
   first whole millisecond at which `|x − 1| < rest_threshold` and
   `|x'| < rest_threshold·√(k/m)`, at most 10 000 ms after it starts (after
   its `delay_ms`). That settle time is the track's duration for batch
   completion (§17.5), so `onTransitionComplete` dispatches when the springs
   settle. Clients may animate with their toolkit's own spring as long as it
   has the resolved `ζ` and `ω0 = √(k/m)`.
3. **Re-targeting keeps velocity.** When a change (§17.4) re-targets an
   in-flight spring track, the new spring starts from the current presented
   value **and its current velocity**. On the web, change transitions are CSS
   transitions: a re-targeted one continues from its presented value but
   restarts at zero velocity.
4. **Web platform style.** `aether_app_config.json` →
   `"web": { "platform_style": "auto" | "material" | "apple" }`, default
   `"auto"`. `"material"` and `"apple"` are written as
   `data-ae-platform-style` on `<html>`. With `"auto"` the head script
   (`color_scheme.js`) sets the attribute before first paint from the host OS
   (`data-os`): `apple` on iOS, iPadOS and macOS, else `material`. The runtime
   reads it through `resolvePlatformStyle()` (`platform_style.ts`). The
   server-rendered page defines one custom property per spring,
   `--ae-sp-<hash>: <settle>ms linear(...)` for the Material family on
   `:root`, overridden under `:root[data-ae-platform-style=apple]`. A spring
   track's CSS transition is `<property> var(--ae-sp-<hash>) <delay>ms`. The
   `linear()` easing has 33 evenly spaced stops sampled over the settle time.
   Without scripting the page uses the Material family. The style changes
   motion only: Aether-drawn controls keep their look, and browser-drawn
   pickers are never restyled.
5. **Reduced motion.** As §17.6: under the platform's reduced-motion setting
   a spring track jumps to its target, and completion still dispatches on the
   next frame.

## 31. Gestures

`GestureConfig` binds a node's continuous gestures to state keys:
`drag_x_key` / `drag_y_key` (translation, dp), `scale_key` (pinch) and
`rotation_key` (degrees). `bounds`, `snap_points_x` / `snap_points_y`,
`release_spring` and `snap_index_key` give a drag the physics of the
platform's own scroll views. The reference is `common/src/gestures.rs`.
`conformance/testdata/gesture_vectors.json` (generated by
`tools/testing/gen_gesture_vectors.py`) is replayed by the reference, the web
runtime (`gesture_physics_spec.ts`), Android
(`AetherHostCommandTest.gesturePhysicsMatchesTheSharedVectors`), iOS
(`GesturePhysicsTest`) and Flutter (`phase4_layout_scroll_gestures_test.dart`),
each in both platform families. The family is the client's spring family
(§30.1): Material on Android, Apple on iOS, the platform style on the web
(§30.4), the target platform on Flutter.

1. **Live phase.** With bounds or snap points, a drag starts from each key's
   value at gesture start and adds the pointer's translation. Keys reach state
   at most once per frame, as plain drag keys do.
2. **Bounds.** An unset limit is open. Past a limit, the value either stops
   at it (`BOUNDS_BEHAVIOR_CLAMP`) or rubber-bands
   (`BOUNDS_BEHAVIOR_RUBBER_BAND`): an overshoot `x` presents as
   `(1 − 1 / (x·c / d + 1))·d`, UIScrollView's formula, with `c` the
   `rubber_band_coefficient` (default 0.55) and `d` the node's laid-out size
   along the axis, measured when the drag starts. Headless replay, which
   measures no layout, uses the bounds' span when both limits are set and at
   least 1 dp apart, else 400 dp (`rubber_band_dimension`). `UNSPECIFIED` and
   `PLATFORM_DEFAULT` rubber-band in the Apple family and clamp in the Material
   family.
3. **Release.** The release velocity (dp/s, zero when the pointer rested
   100 ms or more before lifting) projects a resting position with the
   family's fling decay: Android's spline-based decay
   (`ViewConfiguration` scroll friction 0.015) in the Material family,
   UIScrollView's normal deceleration rate (0.998 per ms) in the Apple family.
   - An axis's snap points are its `snap_points_x` / `snap_points_y` (dp)
     followed by its `snap_fractions_x` / `snap_fractions_y`, each times the
     node's laid-out width / height measured when the drag starts (a size that
     is not positive counts as 0; headless replay uses the node's frame). The
     index counts in that order.
   - With snap points, the target is the snap point nearest the projection
     clamped to the bounds (ties go to the lower index). Its index is written
     to `snap_index_key` at release (from the x snap points when the x axis has
     any, else the y snap points) and is `$event.snapIndex` for `onDragEnd` /
     `onSwipe`.
   - Without snap points, a value past a limit returns to that limit; a value
     within bounds stays where it was released.
   - The value moves to its target on `release_spring` (unset: the platform
     default spring, §30.1) from its released value with the release velocity,
     writing the key once per frame until the spring settles (§30.2). A new
     touch stops the spring where it is.
   - **Cross-platform invariant.** The families differ in feel, so a release
     may settle on different snap points at moderate velocities. A slow
     release, and a fling strong enough to reach the last snap point, settle
     on the same index in every family (`same_index` vectors).
4. **Pinch and rotate.** While two or more pointers are down, `scale_key`
   becomes its value at gesture start (default 1) times the gesture's scale,
   and `rotation_key` its value at gesture start (default 0) plus the
   gesture's rotation in degrees. A drag on the same node keeps working, so
   two-finger pan and zoom compose.
   - **Limits.** Past `[min_scale, max_scale]` or `[min_rotation,
     max_rotation]` (degrees) the value follows `transform_behavior`:
     `BOUNDS_BEHAVIOR_CLAMP` stops at the limit; a rubber band resists with
     the drag formula of §31.2 (coefficient 0.55), in log space for the scale
     (so zooming in and out resist alike; `d` is the limits' log span, else
     ln 2) and in degrees for the rotation (`d` is the limits' span, else
     90°). `UNSPECIFIED` and `PLATFORM_DEFAULT` rubber-band in **both**
     families: iOS Photos and Android's photo viewers (Google Photos, the
     common `PhotoView`) both over-scale under the fingers and spring back.
   - **Settle.** When the last pointer lifts, a value past its limit springs
     back to the limit on `release_spring` (zero velocity), once per frame; a
     value within its limits stays. A new pinch stops the spring where it is.
   - **End events.** The gesture ends when the **last** pointer lifts (lifting
     one of two fingers ends nothing; a cancelled gesture ends the same way).
     Then, and only then, `onPinchEnd` runs once and `onRotateEnd` runs once,
     always both and always in that order, whichever of scale and rotation
     moved, never per frame. Both get the same `$event.scale` /
     `$event.rotation` (the values the keys settle on) and `$event.focalX` /
     `$event.focalY` (the last focal point: the centroid of the pointers,
     node-local dp, as it was before the fingers began to lift). iOS reads
     the centroid from `UIPinchGestureRecognizer` /
     `UIRotationGestureRecognizer` on every supported version.
5. **Reduced motion.** Under the platform's reduced-motion setting the drag
   still tracks the finger, and a release jumps to its target.
6. **Source lowering.** TSX: `onPinch={(s) => setScale(s)}` and
   `onRotate={(deg) => setAngle(deg)}` name the scale and rotation keys as
   `onDrag` names the drag keys; `dragBounds={{ minX, maxX, minY, maxY,
   behavior }}`, `snapPointsX` / `snapPointsY`, `snapIndexKey`,
   `releaseSpring` (a `spring(...)` timing), `minScale` / `maxScale`,
   `minRotation` / `maxRotation`, `transformBehavior` and the
   `onPinchEnd` / `onRotateEnd` handlers set the rest.
   - Compose: `detectTransformGestures`, `transformable` (`coerceIn` limits),
     `Modifier.dragBounds` / `snapPoints` / `releaseSpring` /
     `transformBounds` / `onPinchEnd` / `onRotateEnd`, and
     `Modifier.anchoredDraggable` on a `remember { AnchoredDraggableState(
     initialValue, anchors = DraggableAnchors { key at offset }, animationSpec)
     }`. The anchors become snap points and bounds, the state's offset the
     drag key `<state>Offset`, `currentValue` / `targetValue` /
     `settledValue` the snap index `<state>Index` (anchor keys read as their
     indices), and a spring `animationSpec` the release spring.
   - SwiftUI: `MagnifyGesture`, `RotateGesture` (`min(max(...))` limits),
     their `.onEnded` (`onPinchEnd` / `onRotateEnd`, the value read as the end
     event), and `.dragBounds` / `.snapPoints` / `.releaseSpring` /
     `.transformBounds`.
   - Flutter: `GestureDetector(onScaleUpdate:)` (`d.scale` and `d.rotation`,
     `.clamp` limits; a state assigned the radians `d.rotation` is derived from
     a degrees key, one assigned `d.rotation * 180 / pi` is the key itself;
     any other write to a derived radians state is error `AE1107`),
     `onScaleEnd` (`onPinchEnd`) and `DragPhysics`.

   All of them lower to the same attributes.

---

## 32. Bottom-sheet detents

A `NODE_TYPE_DIALOG` with `DIALOG_PRESENTATION_BOTTOM_SHEET` may declare resting
heights (`dialog_sheet_detents`, field 229), a two-way active-detent index key
(`dialog_sheet_detent_key`, field 230), an optional drag-indicator override
(`dialog_sheet_drag_indicator`, field 231), and a non-modal background
interaction ceiling (`dialog_sheet_background_interaction_up_to`, field 232).

1. **Resolution.** Each `SheetDetent` resolves against the available viewport
   height `vp` and measured content height `content`: `fraction` to
   `clamp(f, 0, 1) * vp`, `height_dp` to `min(h, vp)`, and `fit_content` to
   `min(content, vp)`. Non-positive entries are ignored. When
   `dialog_sheet_detents` is empty, `dialog_sheet_peek_fraction` in `(0, 1)`
   resolves to `[peek * vp, vp]`, else `[vp]`.
2. **Release selection.** Releasing a vertical drag at `current_height` with
   downward velocity `velocity_y` projects `current_height - fling_distance(velocity_y, family)`
   using the platform family's fling decay (§31.3). If the sheet is dismissible
   and the projected height is below half of the smallest detent, the sheet
   dismisses; otherwise it settles on the nearest detent (ties go to the taller
   detent) and writes its 0-based index to `dialog_sheet_detent_key`.
3. **Two-way key.** An app write of an integer index to
   `dialog_sheet_detent_key` clamps to `[0, detents.len() - 1]` and moves the
   sheet to that detent.
4. **Drag indicator.** An explicit `dialog_sheet_drag_indicator` wins. Unset
   uses the platform default: shown on 2+ detents on Apple platforms, always
   shown on Material platforms.
5. **Background interaction.** Non-modal sheets always allow background
   interaction. Modal sheets allow background interaction when
   `dialog_sheet_background_interaction_up_to` is set and `active_index <= up_to`
   (iOS maps this to `.presentationBackgroundInteraction(.enabled(upThrough:))`).
6. **Reference.** `common/src/sheet_detents.rs` pinned by
   `conformance/testdata/sheet_detent_vectors.json`, replayed by Rust, Android,
   iOS, Flutter, and Web.
## 33. Dual-thumb range slider

When `slider_range_end_key` (field 233) is non-empty on a `NODE_TYPE_SLIDER`,
the slider renders two thumbs on a single track: the existing value key holds
the start value and `slider_range_end_key` holds the end value. It reuses
`min_value`, `max_value`, `value_step`, tick visibility, haptic, and accent
fields.

1. **Clamping & minimum distance.** Both thumbs quantize to `value_step` (when
   `> 0`) and clamp to `[min, max]`. When `slider_min_distance` (field 234) is
   `> 0`, `end - start >= min(slider_min_distance, max - min)` is enforced by
   holding the stationary thumb fixed and clamping the moved thumb against it.
2. **Accessibility.** Each thumb is exposed as its own adjustable element
   ("minimum" / "maximum") supporting incremental step adjustments (`step` when
   `> 0`, else `(max - min) / 10`).
3. **Clients.** Android renders Material 3 `RangeSlider`; iOS renders a custom
   two-thumb control (`AetherRangeSlider`) matching system `Slider` metrics with
   per-thumb `.accessibilityAdjustableAction`; Flutter renders `RangeSlider`;
   Web renders two `<input type="range">` elements inside `.ae-range-slider`
   enforced by `enforceRangeSliderPair`.
4. **Reference.** `common/src/range_slider.rs` (`clamp_range`, `step_range`)
   pinned by `conformance/testdata/range_slider_vectors.json`, replayed by Rust,
   Android, iOS, Flutter, and Web.



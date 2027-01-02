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

"""Agent tools (`useTool`, `UIScreen.agent_tools`) for the native app shells.

Each compiled route (`dist/<route>.pb`, a `LayoutResponse`) carries its
screen's tools. The OS agent surfaces need them at build time -- Android
AppFunctions are KSP-generated methods, iOS App Intents are Swift structs -- so
this module:

1. reads the tools of every route (`collect_agent_tools`) with a minimal
   protobuf reader (no generated code, as `build_app.py` reads `mcp_app_meta`);
2. writes them to one manifest, `dist/_aether/agent_tools.json`
   (`write_agent_tools_manifest`, run by `build_app.py`), which the app
   scaffolders read;
3. renders the platform sources from that manifest: Kotlin AppFunctions
   (`kotlin_app_functions`), Swift App Intents (`swift_app_intents`), and Dart
   descriptors (`dart_tool_descriptors`).

Every generated tool forwards to the SDK's runtime bridge with the tool's wire
name (`wireName`, AE1098) and its arguments as JSON keyed by wire names; the
shared Rust core (`core/src/agent_tools.rs`) maps them back to the author's
names, checks the tool's guard on the live screen, runs it and returns its
result. Only host-language identifiers are mangled (`.` / `-` -> `_`); the wire
names agents see never are.
"""

from __future__ import annotations

import argparse
import json
import os
import re
from typing import Any, Iterator

AGENT_TOOLS_MANIFEST = "_aether/agent_tools.json"

# `LayoutResponse.visual_tree` and `UIScreen.agent_tools`.
_PB_LAYOUT_RESPONSE_VISUAL_TREE = 2
_PB_UISCREEN_AGENT_TOOLS = 29
# dist/ directories that never hold routes.
_NON_ROUTE_DIRS = frozenset({"_aether", "native_views", "mcp_apps"})

_PARAM_TYPES = {
    1: "string",
    2: "number",
    3: "integer",
    4: "boolean",
    5: "string_array",
    6: "object",
}
_NAME_RE = re.compile(r"^[A-Za-z0-9_.-]{1,128}$")
_MAX_PARAM_DEPTH = 8


def _varint(buf: bytes, pos: int) -> tuple[int, int]:
  """Reads a base-128 varint at `pos` and returns `(value, next_pos)`."""
  result = 0
  shift = 0
  while True:
    if pos >= len(buf):
      raise ValueError("truncated varint")
    b = buf[pos]
    pos += 1
    result |= (b & 0x7F) << shift
    if not b & 0x80:
      return result, pos
    shift += 7
    if shift > 63:
      raise ValueError("varint too long")


def _fields(buf: bytes) -> Iterator[tuple[int, int, Any]]:
  """Yields (field, wire type, value) for a message's top-level fields."""
  pos = 0
  n = len(buf)
  while pos < n:
    key, pos = _varint(buf, pos)
    field, wire = key >> 3, key & 7
    if field == 0:
      raise ValueError("field number 0")
    if wire == 0:
      value, pos = _varint(buf, pos)
    elif wire == 1:
      value, pos = buf[pos : pos + 8], pos + 8
    elif wire == 2:
      length, pos = _varint(buf, pos)
      value, pos = buf[pos : pos + length], pos + length
    elif wire == 5:
      value, pos = buf[pos : pos + 4], pos + 4
    else:
      raise ValueError(f"unsupported wire type {wire}")
    if pos > n:
      raise ValueError("truncated field")
    yield field, wire, value


def _s(value: Any) -> str:
  return bytes(value).decode("utf-8")


def decode_param(buf: bytes, depth: int = 0) -> dict[str, Any] | None:
  """Decodes one `AgentToolParam`; None when its names are invalid."""
  p: dict[str, Any] = {
      "name": "",
      "wireName": "",
      "description": "",
      "type": "string",
      "required": False,
      "enumValues": [],
      "pattern": "",
      "properties": [],
  }
  for field, wire, value in _fields(buf):
    if wire == 2 and field in (1, 2, 3, 7):
      p[{1: "name", 2: "wireName", 3: "description", 7: "pattern"}[field]] = _s(
          value
      )
    elif field == 4 and wire == 0:
      p["type"] = _PARAM_TYPES.get(value, "string")
    elif field == 5 and wire == 0:
      p["required"] = bool(value)
    elif field == 6 and wire == 2:
      p["enumValues"].append(_s(value))
    elif field == 10 and wire == 2 and depth < _MAX_PARAM_DEPTH:
      sub = decode_param(value, depth + 1)
      if sub is not None:
        p["properties"].append(sub)
  if not _NAME_RE.match(p["name"]) or (
      p["wireName"] and not _NAME_RE.match(p["wireName"])
  ):
    return None
  p["description"] = p["description"].strip()
  if not p["wireName"]:
    p["wireName"] = p["name"]
  if p["type"] != "object":
    p["properties"] = []
  return p


def decode_tool(buf: bytes) -> dict[str, Any] | None:
  """Decodes one `AgentToolDeclaration`; None when its names are invalid."""
  t: dict[str, Any] = {
      "name": "",
      "wireName": "",
      "title": "",
      "description": "",
      "parameters": [],
      "readOnlyHint": False,
      "consequentialHint": False,
      "untrustedContentHint": False,
      "exposedTo": [],
      "sourceFormNodeId": "",
      "autoSubmit": False,
      "executionScope": "foreground",
  }
  for field, wire, value in _fields(buf):
    if wire == 2 and field in (1, 2, 3, 12, 15):
      key = {
          1: "name",
          2: "wireName",
          3: "description",
          12: "sourceFormNodeId",
          15: "title",
      }[field]
      t[key] = _s(value)
    elif field == 4 and wire == 2:
      p = decode_param(value)
      if p is not None:
        t["parameters"].append(p)
    elif wire == 0 and field in (8, 9, 10, 13):
      key = {
          8: "readOnlyHint",
          9: "consequentialHint",
          10: "untrustedContentHint",
          13: "autoSubmit",
      }[field]
      t[key] = bool(value)
    elif field == 11 and wire == 2:
      origin = _s(value).strip()
      if origin:
        t["exposedTo"].append(origin)
    elif field == 14 and wire == 0:
      t["executionScope"] = "background" if value == 2 else "foreground"
  if not _NAME_RE.match(t["name"]) or (
      t["wireName"] and not _NAME_RE.match(t["wireName"])
  ):
    return None
  if not t["wireName"]:
    t["wireName"] = t["name"]
  t["title"] = t["title"].strip()
  t["description"] = t["description"].strip()
  return t


def read_route_agent_tools(pb_path: str) -> list[dict[str, Any]]:
  """The agent tools of a compiled route (`dist/<route>.pb`)."""
  try:
    with open(pb_path, "rb") as f:
      data = f.read()
    tools = []
    for field, wire, value in _fields(data):
      if field == _PB_LAYOUT_RESPONSE_VISUAL_TREE and wire == 2:
        for sfield, swire, svalue in _fields(value):
          if sfield == _PB_UISCREEN_AGENT_TOOLS and swire == 2:
            tool = decode_tool(svalue)
            if tool is not None:
              tools.append(tool)
        break
    return tools
  except (OSError, ValueError, UnicodeDecodeError):
    return []


def collect_agent_tools(
    dist_dir: str,
) -> tuple[list[dict[str, Any]], list[str]]:
  """Every route's tools, one entry per wire name, and warnings.

  A wire name declared by several routes is one OS-level tool: the runtime
  runs it on whichever screen shows. Its first declaration (by route path)
  describes it; routes whose declaration differs are reported.

  Args:
    dist_dir: The app's dist/ directory.

  Returns:
    (tools, warnings): each tool carries `routes`, the routes declaring it.
  """
  by_wire: dict[str, dict[str, Any]] = {}
  warnings: list[str] = []
  if not os.path.isdir(dist_dir):
    return [], warnings
  for walk_root, dirs, files in os.walk(dist_dir):
    if os.path.samefile(walk_root, dist_dir):
      dirs[:] = [d for d in dirs if d not in _NON_ROUTE_DIRS]
    dirs[:] = sorted(d for d in dirs if not d.startswith("."))
    for f in sorted(files):
      if not f.endswith(".pb") or f.startswith("tokens."):
        continue
      pb_path = os.path.join(walk_root, f)
      route = os.path.relpath(pb_path, dist_dir)[: -len(".pb")].replace(
          os.sep, "/"
      )
      for tool in read_route_agent_tools(pb_path):
        seen = by_wire.get(tool["wireName"])
        if seen is None:
          by_wire[tool["wireName"]] = dict(tool, routes=[route])
          continue
        seen["routes"].append(route)
        mine = {k: v for k, v in tool.items() if k != "routes"}
        theirs = {k: v for k, v in seen.items() if k != "routes"}
        if mine != theirs:
          warnings.append(
              f"agent tool `{tool['wireName']}` is declared differently on"
              f" /{route} and /{seen['routes'][0]}; the OS sees the"
              f" /{seen['routes'][0]} declaration"
          )
  return list(by_wire.values()), warnings


def write_agent_tools_manifest(dist_dir: str) -> list[dict[str, Any]]:
  """Writes `dist/_aether/agent_tools.json`; removes it when no route has tools."""
  tools, warnings = collect_agent_tools(dist_dir)
  for w in warnings:
    print(f"⚠️  [Agent Tools] {w}")
  path = os.path.join(dist_dir, AGENT_TOOLS_MANIFEST)
  if not tools:
    if os.path.isfile(path):
      os.remove(path)
    return tools
  os.makedirs(os.path.dirname(path), exist_ok=True)
  with open(path, "w", encoding="utf-8") as f:
    json.dump({"version": 1, "tools": tools}, f, indent=2, sort_keys=True)
    f.write("\n")
  return tools


def read_agent_tools_manifest(dist_dir: str) -> list[dict[str, Any]]:
  """The tools of `dist/_aether/agent_tools.json` (empty when absent)."""
  path = os.path.join(dist_dir, AGENT_TOOLS_MANIFEST)
  try:
    with open(path, "r", encoding="utf-8") as f:
      data = json.load(f)
  except (OSError, ValueError):
    return []
  tools = data.get("tools") if isinstance(data, dict) else None
  if not isinstance(tools, list):
    return []
  return [
      t
      for t in tools
      if isinstance(t, dict) and _NAME_RE.match(str(t.get("wireName", "")))
  ]


# --- Host-language identifiers ----------------------------------------------

_KOTLIN_KEYWORDS = frozenset(
    "as break class continue do else false for fun if in interface is null"
    " object package return super this throw true try typealias typeof val var"
    " when while".split()
)
_SWIFT_KEYWORDS = frozenset(
    "associatedtype class deinit enum extension fileprivate func import init"
    " inout internal let open operator private protocol public rethrows static"
    " struct subscript typealias var break case continue default defer do else"
    " fallthrough for guard if in repeat return switch where while as Any catch"
    " false is nil super self Self throw throws true try".split()
)
_DART_KEYWORDS = frozenset(
    "abstract as assert async await break case catch class const continue"
    " covariant default deferred do dynamic else enum export extends extension"
    " external factory false final finally for Function get hide if implements"
    " import in interface is late library mixin new null on operator part"
    " required rethrow return set show static super switch sync this throw true"
    " try typedef var void while with yield".split()
)


def identifier(name: str, keywords: frozenset[str] = frozenset()) -> str:
  """`name` as an identifier: `[A-Za-z0-9_]`, not starting with a digit."""
  out = re.sub(r"[^A-Za-z0-9_]", "_", name) or "_"
  if out[0].isdigit():
    out = "_" + out
  if out in keywords:
    out += "_"
  return out


def pascal(name: str) -> str:
  """`search_flights` / `search.flights` -> `SearchFlights`."""
  parts = [p for p in re.split(r"[^A-Za-z0-9]+", name) if p]
  out = "".join(p[0].upper() + p[1:] for p in parts) or "Tool"
  return ("T" + out) if out[0].isdigit() else out


def _unique(names: list[str]) -> list[str]:
  seen: dict[str, int] = {}
  out = []
  for n in names:
    k = n
    i = 2
    while k in seen:
      k = f"{n}{i}"
      i += 1
    seen[k] = 1
    out.append(k)
  return out


def humanize(name: str) -> str:
  """`search_flights` / `searchFlights` -> `Search flights`."""
  words = re.sub(r"([a-z0-9])([A-Z])", r"\1 \2", name)
  words = re.sub(r"[_.\-]+", " ", words).strip().lower()
  return (words[0].upper() + words[1:]) if words else name


def _title(tool: dict[str, Any]) -> str:
  return tool.get("title") or humanize(tool["name"])


def _param_description(p: dict[str, Any]) -> str:
  return p.get("description") or humanize(p["name"])


def _comment(text: str, *, kdoc: bool = False) -> str:
  """Keep a generated doc comment on one line."""
  if kdoc:
    # Kotlin nests block comments. Even a MIME type like image/* opens one.
    text = text.replace("/*", "/ *")
  return " ".join(text.replace("*/", "* /").split())


# --- Kotlin: AppFunctions ---------------------------------------------------


def _kotlin_str(s: str) -> str:
  return (
      '"'
      + s.replace("\\", "\\\\")
      .replace('"', '\\"')
      .replace("$", "\\$")
      .replace("\n", "\\n")
      .replace("\r", "\\r")
      + '"'
  )


_KOTLIN_TYPES = {
    "string": "String",
    "number": "Double",
    "integer": "Long",
    "boolean": "Boolean",
    "string_array": "List<String>",
    "object": "String",
}

KOTLIN_PACKAGE = "com.google.aetherux.generated"
KOTLIN_ENTRY_CLASS = "AetherAppFunctions"
KOTLIN_SERVICE_NAME = "AetherAppFunctionService"
KOTLIN_XML_FILE = "aether_app_functions"


def kotlin_method_names(tools: list[dict[str, Any]]) -> list[str]:
  """The Kotlin method of each tool (its wire name, mangled, unique)."""
  return _unique([identifier(t["wireName"], _KOTLIN_KEYWORDS) for t in tools])


def kotlin_app_functions(tools: list[dict[str, Any]]) -> str:
  """`AetherAppFunctions.kt`: one `@AppFunctionDeclaration` per tool.

  A foreground tool is declared disabled (`isEnabled = false`) and enabled by
  `AetherAppFunctionAvailability` only while a screen that declares it shows and
  its guard holds; a background tool is enabled by default.

  Args:
    tools: The manifest's tools.

  Returns:
    The Kotlin source.
  """
  methods = kotlin_method_names(tools)
  out = [
      (
          "// Generated by tools/agent_tools_codegen.py from"
          f" dist/{AGENT_TOOLS_MANIFEST}. Do not edit."
      ),
      '@file:Suppress("GlobalCoroutineDispatchers")',
      "",
      f"package {KOTLIN_PACKAGE}",
      "",
      "import android.content.Context",
      "import androidx.appfunctions.AppFunctionDeclaration",
      "import androidx.appfunctions.AppFunctionInvalidArgumentException",
      "import androidx.appfunctions.AppFunctionManager",
      "import androidx.appfunctions.AppFunctionService",
      "import androidx.appfunctions.AppFunctionServiceEntryPoint",
      "import com.google.aetherux.render.AgentToolException",
      "import com.google.aetherux.render.AgentTools",
      "import kotlinx.coroutines.CoroutineDispatcher",
      "import kotlinx.coroutines.CoroutineScope",
      "import kotlinx.coroutines.Dispatchers",
      "import kotlinx.coroutines.SupervisorJob",
      "import kotlinx.coroutines.launch",
      "import org.json.JSONArray",
      "import org.json.JSONObject",
      "",
      "/** The screens' agent tools (`useTool`), as AppFunctions. */",
      "@AppFunctionServiceEntryPoint(",
      f"  serviceName = {_kotlin_str(KOTLIN_SERVICE_NAME)},",
      f"  appFunctionXmlFileName = {_kotlin_str(KOTLIN_XML_FILE)},",
      ")",
      f"abstract class {KOTLIN_ENTRY_CLASS} : AppFunctionService() {{",
  ]
  for tool, method in zip(tools, methods):
    params = tool.get("parameters", [])
    # Allocate the local container last so parameter names stay stable.
    *pnames, args_var = _unique(
        [identifier(p["wireName"], _KOTLIN_KEYWORDS) for p in params] + ["args"]
    )
    out.append("  /**")
    out.append(f"   * {_comment(tool.get('description') or _title(tool), kdoc=True)}")
    if params:
      out.append("   *")
    for p, pn in zip(params, pnames):
      out.append(f"   * @param {pn} {_comment(_param_description(p), kdoc=True)}")
    out.append("   * @return The tool's result.")
    out.append("   */")
    enabled = "true" if tool.get("executionScope") == "background" else "false"
    out.append(
        "  @AppFunctionDeclaration(isDescribedByKDoc = true, isEnabled ="
        f" {enabled})"
    )
    sig = []
    for p, pn in zip(params, pnames):
      ty = _KOTLIN_TYPES.get(p["type"], "String")
      sig.append(
          f"    {pn}: {ty}" + ("" if p.get("required") else "? = null") + ","
      )
    if sig:
      out.append(f"  suspend fun {method}(")
      out.extend(sig)
      out.append("  ): String {")
    else:
      out.append(f"  suspend fun {method}(): String {{")
    out.append(f"    val {args_var} = JSONObject()")
    for p, pn in zip(params, pnames):
      key = _kotlin_str(p["wireName"])
      if p["type"] == "string_array":
        value = f"JSONArray({pn})"
      elif p["type"] == "object":
        value = f"jsonValue({pn})"
      else:
        value = pn
      if p.get("required"):
        out.append(f"    {args_var}.put({key}, {value})")
      else:
        out.append(f"    if ({pn} != null) {args_var}.put({key}, {value})")
    out.append(
        f"    return invokeTool({_kotlin_str(tool['wireName'])},"
        f" {args_var}.toString())"
    )
    out.append("  }")
    out.append("")
  out += [
      "  private fun jsonValue(json: String): Any =",
      "    try {",
      "      JSONObject(json)",
      "    } catch (e: org.json.JSONException) {",
      (
          '      throw AppFunctionInvalidArgumentException("Expected a JSON'
          ' object")'
      ),
      "    }",
      "",
      (
          "  private suspend fun invokeTool(name: String, argsJson: String):"
          " String ="
      ),
      "    try {",
      "      AgentTools.invoke(name, argsJson)",
      "    } catch (e: AgentToolException) {",
      "      throw AppFunctionInvalidArgumentException(e.message)",
      "    }",
      "}",
      "",
      "/**",
      (
          " * Keeps each foreground AppFunction enabled only while a screen"
          " that declares"
      ),
      " * its tool shows and the tool's guard holds. Call [install] once, from",
      " * `Application.onCreate`.",
      " */",
      "object AetherAppFunctionAvailability {",
      "  /** Wire name -> AppFunction id (`<entry class>#<method>`). */",
      "  val functionIds: Map<String, String> =",
      "    mapOf(",
  ]
  for tool, method in zip(tools, methods):
    if tool.get("executionScope") == "background":
      continue
    fid = f"{KOTLIN_PACKAGE}.{KOTLIN_ENTRY_CLASS}#{method}"
    out.append(f"      {_kotlin_str(tool['wireName'])} to {_kotlin_str(fid)},")
  out += [
      "    )",
      "",
      "  fun install(",
      "    context: Context,",
      (
          "    manager: AppFunctionManager? ="
          " AppFunctionManager.getInstance(context.applicationContext),"
      ),
      "    dispatcher: CoroutineDispatcher = Dispatchers.Default,",
      "  ): AutoCloseable {",
      "    if (manager == null) return AutoCloseable {}",
      "    val job = SupervisorJob()",
      "    val scope = CoroutineScope(job + dispatcher)",
      "    val lock = Any()",
      "    var applied: Map<String, Boolean> = emptyMap()",
      "    val handle =",
      "      AgentTools.addListener { tools ->",
      (
          "        val available = tools.filter { it.available }.map {"
          " it.wireName }.toSet()"
      ),
      (
          "        val wanted = functionIds.mapValues { (wire, _) -> wire in"
          " available }"
      ),
      "        val changed =",
      "          synchronized(lock) {",
      "            wanted.filter { (wire, on) -> applied[wire] != on }.also {",
      "              applied = wanted",
      "            }",
      "          }",
      "        if (changed.isEmpty()) return@addListener",
      "        scope.launch {",
      "          for ((wire, on) in changed) {",
      "            val id = functionIds[wire] ?: continue",
      "            try {",
      "              manager.setAppFunctionEnabled(",
      "                id,",
      "                if (on) AppFunctionManager.APP_FUNCTION_STATE_ENABLED",
      "                else AppFunctionManager.APP_FUNCTION_STATE_DISABLED,",
      "              )",
      "            } catch (e: IllegalArgumentException) {",
      (
          "              // Not indexed yet (first launch): the next change"
          " retries."
      ),
      "              synchronized(lock) {",
      "                if (applied[wire] == on) applied = applied - wire",
      "              }",
      "            }",
      "          }",
      "        }",
      "      }",
      "    return AutoCloseable {",
      "      handle.close()",
      "      job.cancel()",
      "    }",
      "  }",
      "}",
      "",
  ]
  return "\n".join(out)


# --- Swift: App Intents -----------------------------------------------------


def _swift_str(s: str) -> str:
  return (
      '"'
      + s.replace("\\", "\\\\")
      .replace('"', '\\"')
      .replace("\t", "\\t")
      .replace("\n", "\\n")
      .replace("\r", "\\r")
      + '"'
  )


_SWIFT_TYPES = {
    "string": "String",
    "number": "Double",
    "integer": "Int",
    "boolean": "Bool",
    "string_array": "[String]",
    "object": "String",
}

# App Shortcuts the system offers without setup (Apple's limit is 10).
_MAX_APP_SHORTCUTS = 10


def swift_app_intents(tools: list[dict[str, Any]]) -> str:
  """`AetherGeneratedAppIntents.swift`: one `AppIntent` per tool.

  A foreground tool opens the app (`openAppWhenRun`), so it runs on the screen
  that declares it; the runtime refuses it when no such screen shows or its
  guard does not hold.

  Args:
    tools: The manifest's tools.

  Returns:
    The Swift source.
  """
  structs = _unique([pascal(t["wireName"]) + "Intent" for t in tools])
  out = [
      (
          "// Generated by tools/agent_tools_codegen.py from"
          f" dist/{AGENT_TOOLS_MANIFEST}. Do not edit."
      ),
      "import AetherUXSdk",
      "import AppIntents",
      "import Foundation",
      "",
  ]
  for tool, struct in zip(tools, structs):
    params = tool.get("parameters", [])
    # Allocate the local container last so parameter names stay stable.
    *pnames, args_var = _unique(
        [identifier(p["wireName"], _SWIFT_KEYWORDS) for p in params] + ["args"]
    )
    desc = tool.get("description") or _title(tool)
    foreground = (
        "true" if tool.get("executionScope") != "background" else "false"
    )
    out += [
        f"/// {_comment(desc)}",
        "@available(iOS 16.0, macOS 13.0, *)",
        f"struct {struct}: AppIntent {{",
        (
            "  static var title: LocalizedStringResource ="
            f" {_swift_str(_title(tool))}"
        ),
        (
            "  static var description: IntentDescription ="
            f" IntentDescription({_swift_str(desc)})"
        ),
        f"  static var openAppWhenRun: Bool = {foreground}",
        "",
    ]
    for p, pn in zip(params, pnames):
      ty = _SWIFT_TYPES.get(p["type"], "String")
      opt = "" if p.get("required") else "?"
      out.append(
          f"  @Parameter(title: {_swift_str(humanize(p['name']))},"
          f" description: {_swift_str(_param_description(p))})"
      )
      out.append(f"  var {pn}: {ty}{opt}")
    if params:
      out.append("")
    out += [
        "  @MainActor",
        (
            "  func perform() async throws -> some IntentResult &"
            " ReturnsValue<String> {"
        ),
    ]
    if tool.get("consequentialHint"):
      out.append("    try await requestConfirmation()")
    out.append(f"    var {args_var}: [String: Any] = [:]")
    for p, pn in zip(params, pnames):
      key = _swift_str(p["wireName"])
      value = pn
      if p["type"] == "object":
        value = f"Intents.jsonObject({pn})"
      if p.get("required"):
        out.append(f"    {args_var}[{key}] = {value}")
      else:
        if p["type"] == "object":
          out.append(
              f"    if let v = {pn} {{ {args_var}[{key}] ="
              " Intents.jsonObject(v) }"
          )
        else:
          out.append(f"    if let v = {pn} {{ {args_var}[{key}] = v }}")
    out += [
        "    let result = try await Intents.shared.invoke(",
        f"      tool: {_swift_str(tool['wireName'])}, arguments: {args_var})",
        "    return .result(value: result)",
        "  }",
        "}",
        "",
    ]
  shortcut_tools = [
      (t, s)
      for t, s in zip(tools, structs)
      if not any(p.get("required") for p in t.get("parameters", []))
  ][:_MAX_APP_SHORTCUTS]
  if shortcut_tools:
    out += [
        "/// The tools that need no argument, as App Shortcuts.",
        "@available(iOS 16.0, macOS 13.0, *)",
        "struct AetherAppShortcuts: AppShortcutsProvider {",
        "  static var appShortcuts: [AppShortcut] {",
    ]
    for t, s in shortcut_tools:
      # Inside a string interpolation literal: no quote, backslash or newline.
      phrase = " ".join(re.sub(r'[\\"]', " ", _title(t)).split())
      out += [
          "    AppShortcut(",
          f"      intent: {s}(),",
          f'      phrases: ["{phrase} in \\(.applicationName)"],',
          f"      shortTitle: {_swift_str(_title(t))},",
          '      systemImageName: "sparkles"',
          "    )",
      ]
    out += ["  }", "}", ""]
  return "\n".join(out)


# --- Dart descriptors -------------------------------------------------------


def _dart_str(s: str) -> str:
  return (
      "'"
      + s.replace("\\", "\\\\")
      .replace("'", "\\'")
      .replace("$", "\\$")
      .replace("\n", "\\n")
      .replace("\r", "\\r")
      + "'"
  )


def _dart_param(p: dict[str, Any], indent: str) -> list[str]:
  """The `AgentToolParam(...)` lines of parameter `p`."""
  out = [
      f"{indent}AgentToolParam(",
      f"{indent}  name: {_dart_str(p['name'])},",
      f"{indent}  wireName: {_dart_str(p['wireName'])},",
      f"{indent}  description: {_dart_str(p.get('description', ''))},",
      f"{indent}  type: {_dart_str(p['type'])},",
      f"{indent}  required: {'true' if p.get('required') else 'false'},",
  ]
  if p.get("enumValues"):
    vals = ", ".join(_dart_str(v) for v in p["enumValues"])
    out.append(f"{indent}  enumValues: [{vals}],")
  if p.get("properties"):
    out.append(f"{indent}  properties: [")
    for q in p["properties"]:
      out += _dart_param(q, indent + "    ")
    out.append(f"{indent}  ],")
  out.append(f"{indent}),")
  return out


def dart_tool_descriptors(tools: list[dict[str, Any]]) -> str:
  """`lib/mcp/aether_generated_tools.dart`: the app's tools as descriptors."""
  out = [
      (
          "// Generated by tools/agent_tools_codegen.py from"
          f" dist/{AGENT_TOOLS_MANIFEST}. Do not edit."
      ),
      "import 'package:aether_flutter/aether_flutter.dart';",
      "",
      "/// Every agent tool (`useTool`) the app's screens declare.",
      "abstract final class AetherGeneratedTools {",
      "  static const List<AgentToolDescriptor> all = [",
  ]
  for t in tools:
    out += [
        "    AgentToolDescriptor(",
        f"      name: {_dart_str(t['name'])},",
        f"      wireName: {_dart_str(t['wireName'])},",
        f"      title: {_dart_str(_title(t))},",
        f"      description: {_dart_str(t.get('description', ''))},",
        (
            "      executionScope:"
            f" {_dart_str(t.get('executionScope', 'foreground'))},"
        ),
        f"      readOnlyHint: {'true' if t.get('readOnlyHint') else 'false'},",
        (
            "      consequentialHint:"
            f" {'true' if t.get('consequentialHint') else 'false'},"
        ),
        (
            "      untrustedContentHint:"
            f" {'true' if t.get('untrustedContentHint') else 'false'},"
        ),
        "      exposedTo: ["
        + ", ".join(_dart_str(v) for v in t.get("exposedTo", []))
        + "],",
        f"      sourceFormNodeId: {_dart_str(t.get('sourceFormNodeId', ''))},",
        f"      autoSubmit: {'true' if t.get('autoSubmit') else 'false'},",
        "      parameters: [",
    ]
    for p in t.get("parameters", []):
      out += _dart_param(p, "        ")
    out += ["      ],", "    ),"]
  out += ["  ];", "}", ""]
  return "\n".join(out)


# --- C# descriptors ---------------------------------------------------------


def main(argv: list[str] | None = None) -> None:
  """CLI entry point for generating native agent-tool bindings from JSON."""
  parser = argparse.ArgumentParser(
      description=(
          "Generate native agent-tool bindings from an agent_tools.json"
          " manifest."
      )
  )
  parser.add_argument(
      "--manifest", required=True, help="Path to agent_tools.json manifest."
  )
  parser.add_argument(
      "--kotlin_out", help="Output path for generated AetherAppFunctions.kt."
  )
  args = parser.parse_args(argv)
  with open(args.manifest, "r", encoding="utf-8") as f:
    payload = json.load(f)
  tools = (
      payload.get("tools", payload) if isinstance(payload, dict) else payload
  )
  if args.kotlin_out:
    out_dir = os.path.dirname(os.path.abspath(args.kotlin_out))
    if out_dir:
      os.makedirs(out_dir, exist_ok=True)
    with open(args.kotlin_out, "w", encoding="utf-8") as f:
      f.write(kotlin_app_functions(tools))


if __name__ == "__main__":
  main()

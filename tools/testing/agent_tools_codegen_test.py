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

"""tools/agent_tools_codegen.py: the agent-tool manifest and native sources.

Routes are `LayoutResponse` `.pb` files encoded here (the wire format the
bundler writes).
"""

import importlib.util
import os
import shutil
import tempfile
import unittest

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_TOOLS_DIR = os.path.dirname(_THIS_DIR)


def _load(name):
  spec = importlib.util.spec_from_file_location(
      name, os.path.join(_TOOLS_DIR, f"{name}.py")
  )
  if spec is None or spec.loader is None:
    raise ImportError(f"tools/{name}.py not found")
  module = importlib.util.module_from_spec(spec)
  spec.loader.exec_module(module)
  return module


codegen = _load("agent_tools_codegen")


def _varint(n):
  out = bytearray()
  while True:
    b = n & 0x7F
    n >>= 7
    if n:
      out.append(b | 0x80)
    else:
      out.append(b)
      return bytes(out)


def _ld(field, payload):
  if isinstance(payload, str):
    payload = payload.encode("utf-8")
  return _varint(field << 3 | 2) + _varint(len(payload)) + payload


def _vi(field, value):
  return _varint(field << 3) + _varint(value)


def _param(name, ty=1, wire="", desc="", required=False, props=(), enums=()):
  b = _ld(1, name) + _vi(4, ty)
  if wire:
    b += _ld(2, wire)
  if desc:
    b += _ld(3, desc)
  if required:
    b += _vi(5, 1)
  for e in enums:
    b += _ld(6, e)
  for p in props:
    b += _ld(10, p)
  return b


def _tool(
    name,
    wire="",
    desc="",
    params=(),
    scope=1,
    title="",
    form="",
    consequential=False,
):
  b = _ld(1, name) + _vi(14, scope)
  if wire:
    b += _ld(2, wire)
  if desc:
    b += _ld(3, desc)
  for p in params:
    b += _ld(4, p)
  if consequential:
    b += _vi(9, 1)
  if title:
    b += _ld(15, title)
  if form:
    b += _ld(12, form)
  return b


def _route(*tools):
  screen = b"".join(_ld(29, t) for t in tools)
  return _ld(2, screen)


SEARCH = _tool(
    "search_flights",
    desc='Search for "cheap" flights. */ $x',
    title="Search flights",
    params=[
        _param("origin", desc="Departure airport", required=True),
        _param(
            "passengers",
            ty=6,
            props=[
                _param(
                    "adults_traveling_on_this_booking_today",
                    ty=3,
                    wire="adults_traveling_on_this__x9Y8",
                )
            ],
        ),
        _param("cabin", enums=["eco", "biz"]),
        _param("tags", ty=5),
        _param("direct", ty=4),
        _param("max.price", ty=2),
    ],
)
CLEAR = _tool("clear-results", scope=2)


class AgentToolsCodegenTest(unittest.TestCase):

  def setUp(self):
    super().setUp()
    self.dist = tempfile.mkdtemp()
    self.addCleanup(shutil.rmtree, self.dist)

  def _write(self, rel, data):
    path = os.path.join(self.dist, rel)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
      f.write(data)

  def test_decodes_tools_and_writes_the_manifest(self):
    self._write("index.pb", _route(SEARCH))
    self._write("settings/page.pb", _route(SEARCH, CLEAR))
    self._write("_aether/ignored.pb", _route(_tool("ignored")))
    self._write("tokens.android.pb", _route(_tool("ignored2")))
    tools = codegen.write_agent_tools_manifest(self.dist)
    self.assertEqual(
        [t["wireName"] for t in tools], ["search_flights", "clear-results"]
    )
    search = tools[0]
    self.assertEqual(search["routes"], ["index", "settings/page"])
    self.assertEqual(search["title"], "Search flights")
    self.assertEqual(search["executionScope"], "foreground")
    adults = search["parameters"][1]["properties"][0]
    self.assertEqual(adults["wireName"], "adults_traveling_on_this__x9Y8")
    self.assertEqual(adults["type"], "integer")
    self.assertEqual(search["parameters"][2]["enumValues"], ["eco", "biz"])
    self.assertEqual(tools[1]["executionScope"], "background")
    self.assertEqual(codegen.read_agent_tools_manifest(self.dist), tools)

    # No tools left: the manifest goes away.
    for rel in ("index.pb", "settings/page.pb"):
      os.remove(os.path.join(self.dist, rel))
    self.assertEqual(codegen.write_agent_tools_manifest(self.dist), [])
    self.assertFalse(
        os.path.exists(os.path.join(self.dist, codegen.AGENT_TOOLS_MANIFEST))
    )

  def test_reports_conflicting_declarations_and_skips_invalid_tools(self):
    self._write("a.pb", _route(SEARCH, _tool("bad name")))
    self._write("b.pb", _route(_tool("search_flights", desc="other")))
    self._write("broken.pb", b"\xff\xff")
    tools, warnings = codegen.collect_agent_tools(self.dist)
    self.assertEqual([t["wireName"] for t in tools], ["search_flights"])
    self.assertEqual(len(warnings), 1)
    self.assertIn("declared differently", warnings[0])

  def test_kotlin_app_functions(self):
    self._write("index.pb", _route(SEARCH, CLEAR))
    src = codegen.kotlin_app_functions(
        codegen.write_agent_tools_manifest(self.dist)
    )
    self.assertIn(
        "abstract class AetherAppFunctions : AppFunctionService()", src
    )
    self.assertIn(
        "@AppFunctionDeclaration(isDescribedByKDoc = true, isEnabled = false)\n"
        "  suspend fun search_flights(",
        src,
    )
    self.assertIn("    origin: String,\n", src)
    self.assertIn("    passengers: String? = null,\n", src)
    self.assertIn("    tags: List<String>? = null,\n", src)
    self.assertIn("    direct: Boolean? = null,\n", src)
    self.assertIn("    max_price: Double? = null,\n", src)
    self.assertIn(
        'if (max_price != null) args.put("max.price", max_price)', src
    )
    self.assertIn('args.put("origin", origin)', src)
    self.assertIn('if (tags != null) args.put("tags", JSONArray(tags))', src)
    self.assertIn('return invokeTool("search_flights", args.toString())', src)
    # KDoc cannot be closed early, and `$` cannot interpolate in strings.
    self.assertIn('Search for "cheap" flights. * / $x', src)
    self.assertNotIn("flights. */", src)
    # The background tool is enabled by default and not toggled.
    self.assertIn(
        "isEnabled = true)\n  suspend fun clear_results(): String {", src
    )
    self.assertIn(
        '"search_flights" to'
        ' "com.google.aetherux.generated.AetherAppFunctions#search_flights"',
        src,
    )
    self.assertNotIn('"clear-results" to', src)
    self.assertIn("  fun install(\n    context: Context,\n", src)
    self.assertIn("  ): AutoCloseable {\n", src)

    kt_out = os.path.join(self.dist, "AetherAppFunctions.kt")
    codegen.main([
        "--manifest",
        os.path.join(self.dist, codegen.AGENT_TOOLS_MANIFEST),
        "--kotlin_out",
        kt_out,
    ])
    with open(kt_out, "r", encoding="utf-8") as f:
      self.assertEqual(f.read(), src)

  def test_kotlin_wildcards_do_not_open_nested_comments(self):
    tool = _tool(
        "upload",
        desc="Upload image/* files.",
        params=[_param("mime", desc="Use */* to accept all types.")],
    )
    self._write("index.pb", _route(tool))
    tools = codegen.write_agent_tools_manifest(self.dist)

    kotlin = codegen.kotlin_app_functions(tools)
    self.assertIn("   * Upload image/ * files.", kotlin)
    self.assertIn("   * @param mime Use * / * to accept all types.", kotlin)
    self.assertIn("/// Upload image/* files.", codegen.swift_app_intents(tools))

  def test_args_parameter_is_not_shadowed_by_the_argument_container(self):
    tool = _tool(
        "run",
        params=[_param("args"), _param("args2", required=True)],
    )
    self._write("index.pb", _route(tool))
    tools = codegen.write_agent_tools_manifest(self.dist)

    kotlin = codegen.kotlin_app_functions(tools)
    self.assertIn("    args: String? = null,", kotlin)
    self.assertIn("val args3 = JSONObject()", kotlin)
    self.assertIn('if (args != null) args3.put("args", args)', kotlin)
    self.assertIn('args3.put("args2", args2)', kotlin)
    self.assertIn('return invokeTool("run", args3.toString())', kotlin)

    swift = codegen.swift_app_intents(tools)
    self.assertIn("  var args: String?\n", swift)
    self.assertIn("var args3: [String: Any] = [:]", swift)
    self.assertIn('if let v = args { args3["args"] = v }', swift)
    self.assertIn('args3["args2"] = args2', swift)
    self.assertIn('tool: "run", arguments: args3)', swift)

  def test_swift_app_intents(self):
    pay = _tool("pay_invoice", title="Pay invoice", consequential=True)
    self._write("index.pb", _route(SEARCH, CLEAR, pay))
    src = codegen.swift_app_intents(
        codegen.write_agent_tools_manifest(self.dist)
    )
    self.assertIn("import AetherUXSdk\n", src)
    self.assertIn("struct SearchFlightsIntent: AppIntent {", src)
    self.assertIn(
        'static var title: LocalizedStringResource = "Search flights"', src
    )
    self.assertIn(
        'IntentDescription("Search for \\"cheap\\" flights. */ $x")', src
    )
    self.assertIn("static var openAppWhenRun: Bool = true", src)
    self.assertIn("  var origin: String\n", src)
    self.assertIn("  var passengers: String?\n", src)
    self.assertIn("  var max_price: Double?\n", src)
    self.assertIn('if let v = max_price { args["max.price"] = v }', src)
    self.assertIn("Intents.jsonObject(v)", src)
    self.assertIn('tool: "search_flights", arguments: args)', src)
    self.assertIn("struct ClearResultsIntent: AppIntent {", src)
    self.assertIn("static var openAppWhenRun: Bool = false", src)
    # Consequential tools request OS confirmation before invoking.
    self.assertIn(
        "struct PayInvoiceIntent: AppIntent {\n"
        '  static var title: LocalizedStringResource = "Pay invoice"\n'
        '  static var description: IntentDescription = IntentDescription("Pay'
        ' invoice")\n'
        "  static var openAppWhenRun: Bool = true\n\n"
        "  @MainActor\n"
        "  func perform() async throws -> some IntentResult &"
        " ReturnsValue<String> {\n"
        "    try await requestConfirmation()\n",
        src,
    )
    self.assertEqual(src.count("requestConfirmation()"), 1)
    # Only argument-free tools become App Shortcuts.
    self.assertIn("intent: ClearResultsIntent(),", src)
    self.assertNotIn("intent: SearchFlightsIntent(),", src)
    self.assertIn('phrases: ["Clear results in \\(.applicationName)"]', src)

  def test_swift_app_intents_escape_tabs_in_tool_metadata(self):
    tool = _tool(
        "search",
        title="Search\tflights",
        desc="From\tto",
        params=[_param("route", desc="City\tcode")],
    )
    self._write("index.pb", _route(tool))
    tools = codegen.write_agent_tools_manifest(self.dist)
    swift = codegen.swift_app_intents(tools)

    self.assertNotIn("\t", swift)
    self.assertIn(r'"Search\tflights"', swift)
    self.assertIn(r'IntentDescription("From\tto")', swift)
    self.assertIn(r'description: "City\tcode"', swift)

  def test_app_shortcut_phrases_are_plain_text(self):
    src = codegen.swift_app_intents([{
        "name": "clear",
        "wireName": "clear",
        "title": 'Clear "all"\nresults \\ now',
        "parameters": [],
    }])
    self.assertIn(
        'phrases: ["Clear all results now in \\(.applicationName)"]', src
    )

  def test_dart_descriptors(self):
    self._write("index.pb", _route(SEARCH))
    tools = codegen.write_agent_tools_manifest(self.dist)
    dart = codegen.dart_tool_descriptors(tools)
    self.assertIn("wireName: 'search_flights',", dart)
    self.assertIn("description: 'Search for \"cheap\" flights. */ \\$x',", dart)
    self.assertIn("wireName: 'adults_traveling_on_this__x9Y8',", dart)
    self.assertIn("enumValues: ['eco', 'biz'],", dart)

  def test_dart_descriptors_keep_tool_hints_and_form_link(self):
    dart = codegen.dart_tool_descriptors([{
        "name": "submit_order",
        "wireName": "submit_order",
        "untrustedContentHint": True,
        "exposedTo": ["https://agent.example"],
        "sourceFormNodeId": "checkout",
        "autoSubmit": True,
        "parameters": [],
    }])
    self.assertIn("untrustedContentHint: true,", dart)
    self.assertIn("exposedTo: ['https://agent.example'],", dart)
    self.assertIn("sourceFormNodeId: 'checkout',", dart)
    self.assertIn("autoSubmit: true,", dart)

  def test_identifiers(self):
    self.assertEqual(codegen.identifier("a.b-c"), "a_b_c")
    self.assertEqual(codegen.identifier("1x"), "_1x")
    self.assertEqual(
        codegen.identifier("class", codegen._KOTLIN_KEYWORDS), "class_"
    )
    self.assertEqual(codegen.pascal("search.flights-now"), "SearchFlightsNow")
    self.assertEqual(codegen.pascal("1st"), "T1st")
    self.assertEqual(codegen._unique(["a", "a", "a2"]), ["a", "a2", "a22"])
    # Two wire names that mangle alike stay distinct methods.
    tools = [
        {"wireName": "a.b", "name": "a.b"},
        {"wireName": "a-b", "name": "a-b"},
    ]
    self.assertEqual(codegen.kotlin_method_names(tools), ["a_b", "a_b2"])


if __name__ == "__main__":
  unittest.main()
